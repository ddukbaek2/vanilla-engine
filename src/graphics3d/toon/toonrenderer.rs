//==============================================================================
//! 툰 렌더러. (vanilla.js graphics3d/toon/toonrenderer.js 의 ToonRenderer)
//! - MeshBuilder 의 배열이나 read_glb_arrays 로 읽은 모형을 한 색 재질과 바깥선으로 그린다.
//! - Renderer3D 를 품는다. (원본은 상속) 프레임 시작과 끝, GL 상태 적어 두기와 되돌리기, 화면 사각형, 카메라 상대 렌더 원점, 프레임 블록 고리, 프레임 통계는 Renderer3D 의 것이고 Deref 로 그대로 부른다.
//!   begin_frame 들, end_frame, apply_frame_state, 그림자 패스의 시작과 끝은 같은 이름으로 다시 두어 품질과 그림자, 툰 유니폼 기억, 모서리 어둠 원점을 더한다. 프레임 블록의 툰 칸은 write_frame_block_values 가 쓴다.
//! - 빛: ToonLightSet 하나를 기본으로 든다. 해(방향과 색, 그림자), 하늘색과 땅색의 바탕빛, 채움 빛, 점광과 스포트라이트(TOON_MAXIMUM_POINT_LIGHTS 까지), 림 빛, 하이라이트, 빛 꼴(÷π).
//!   셀 셰이딩은 그늘 램프다. (유니티 툰 셰이더의 바탕, 1 차 그늘, 2 차 그늘과 Step, Feather, 그림자는 그늘 색으로 들어간다, 경계는 fwidth 로 계단 없이, 램프 텍스처도 된다)
//!   해는 램프 색을 통째로, 채움 빛과 점광과 스포트라이트는 램프의 밝기 단계를 받는다. 하이라이트와 림은 단단한 툰 꼴에서 부드러운 꼴까지. 셈은 toonlightset.rs 머리말에 있다.
//!   set_light, set_sun_direction, set_fill_light, set_shade, set_shade_ramp, clear_shade_ramp, set_band_count, set_band_ramp, set_ramp_texture, set_ramp_texture_with_options, set_specular_ramp, clear_specular_ramp, set_rim_light, set_rim_lift, set_rim_shade, set_backlight, set_specular, set_point_lights,
//!   set_point_light_limit, set_light_model 은 기본 묶음을 고친다. 그리기마다 ToonDrawOptions 의 light_set 으로 다른 묶음(create_light_set)을 줄 수 있다.
//! - 노멀: 모형 행렬과 본 행렬의 왼쪽 위 3x3 의 역행렬의 전치로 옮긴다. (늘이고 줄인 모형도 빛이 맞다, 정점 조각이 고친 행렬도 같다)
//! - 재질: 꼭짓점의 색(sRGB), 빛남(바탕색에 곱해 더함), 빛을 받지 않음. 꼭짓점 UV(arrays.uv_data, 2 씩)가 있으면 텍스처를 읽는다.
//! - 그리기 꼴(ToonDrawOptions, 기본값이면 지금까지와 같은 화면):
//!   tint_color [r, g, b, a] sRGB 와 alpha. tint_amount 를 주면(0 ~ 1) 틴트를 곱하지 않고 sRGB 로 섞는다. (맞은 번쩍임, 고장 빨강)
//!   glow_scale 꼭짓점 빛남의 배(기본 1), color_scale 마지막 선형 색의 배(기본 1, 거울에 비친 모습을 어둡게), emissive_color [r, g, b] sRGB 와 emissive_intensity(선형 배, 기본 1, 색 기본 검정).
//!   base_color_texture(바탕색에 곱함, 알파는 불투명도에), emissive_texture(빛남 색에 곱함), uv_transform [u 옮김, v 옮김, u 배, v 배] (KHR_texture_transform 의 offset, scale).
//!   decal_texture 는 바탕색 위에 알파로 덮는다(색 = 텍스처 x decal_color). decal_emission 만큼 그 색으로 빛난다. decal_uv_transform 은 묶음 그림의 한 칸을 고를 때.
//!   alpha_cutoff 는 불투명도가 그보다 작은 화소를 버린다. (0 이면 끔, glTF MASK)
//!   blend_mode: ToonBlendMode::Alpha(기본, 곧은 알파), Premultiplied(미리 곱한 알파), Additive(더하기). Alpha 가 아니면 비치는 것으로 그린다.
//!   soft_edge 는 pow(|dot(N, V)|, soft_edge) 를 불투명도에 곱해 가장자리를 엷게 한다. (0 이면 끔, 프레넬 꼴)
//!   is_mirrored 는 감기를 뒤집어 그린다. None 이면 모형 행렬의 행렬식이 음수일 때 스스로 뒤집는다. 보기 행렬이 거울에 비쳤으면 그것도 더해 뒤집는다.
//!   index_start, index_count 는 몸의 꼭짓점 번호 가운데 그 자리만 그린다. (0 이면 끝까지, GLB 재질 범위, 숨긴 부분) outline_index_start, outline_index_count 는 바깥선 껍데기.
//!   material(ToonMaterial), textures([(유니폼 이름, 텍스처)]), on_before_draw(program, gl, ToonProgramKind) 는 확장 자리다. (toonmaterial.rs 머리말)
//!   light_set(ToonLightSet) 은 그 그리기의 빛 묶음이다. group, is_depth_prepassed 는 ToonDrawQueue 만 읽는다.
//!   receives_shadow (기본 true) 가 false 면 해의 그림자를 보지 않는다. shade_offset 은 빛을 받는 몫에 더해 그늘 경계를 옮긴다. (길티기어 Xrd 의 꼭짓점 색 문턱, 유니티 툰 셰이더의 Shading Grade Map 꼴)
//!   casts_character_shadow (기본 false) 는 해 그림자 판의 캐릭터 칸(ShadowMap::set_character_shadow_enabled)에도 드리운다. (DrawQueue3D::draw_shadows 가 읽는다, casts_shadow 와 상관없다, 비치는 것은 드리우지 않는다)
//!   receives_character_shadow (기본 false) 는 캐릭터 칸의 그림자까지 받는다. 장면 칸과 캐릭터 칸 가운데 더 어두운 쪽을 써서 겹친 자리가 두 번 어두워지지 않는다. 캐릭터 칸은 캐릭터 둘레만 덮어 텍셀이 촘촘하니 그림자 가장자리가 덜 계단진다.
//!   캐릭터 몸은 casts_shadow: false, casts_character_shadow: true, receives_character_shadow: true 로, 그 그림자가 질 땅은 receives_character_shadow: true 로 준다. (받는 것만 받고, 켜지 않은 그리기에는 캐릭터 칸의 그림자가 없다)
//!   casts_shadow 를 켠 채 두면 캐릭터 칸이 없는 품질 단계에서도 장면 칸에 그림자가 남는다. 대신 캐릭터가 움직일 때 장면 칸도 덧그린다. receives_shadow 가 false 면 둘 다 받지 않는다. (LitMaterial 도 받는다)
//!   언리얼 프리미티브의 cast_inset_shadow (<https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/PrimitiveComponent>) 와 같은 자리의 기능이다. "Whether this component should create a per-object shadow that gives higher effective shadow resolution."
//!   shadow_extinction (1 / 월드 거리, 0 이상, 기본 0 이면 끔) 은 그림자 꿰뚫음이다. 해 그림자가 가린 것의 두께에 따라 옅어져 귀나 손가락처럼 얇은 곳의 그림자가 부드럽게 비친다. 받는 몫은 exp(-shadow_extinction x 두께) 다.
//!   두께는 빛 쪽 겉면에서 받는 면까지의 월드 거리다. (그림자 판에서 읽으니 텍셀의 반쯤까지 어긋날 수 있다) 1 이면 1 만큼 지난 자리가 36%, 10 이면 0.1 만큼 지난 자리가 36% 빛을 받는다. 0 은 다 비치는 것이 아니라 셈을 끈 것(가리면 0)이다.
//!   거르기 셋(ShadowFilter)과 캐릭터 칸에 모두 걸리고, 점광과 스포트라이트 그림자에는 걸지 않는다. 켠 그리기만 갈래 shadowExtinction 을 넣은 몸 변형으로 그린다. (품질 항목 ShadowPenetration 이 거짓이면 무시한다, set_shadow_extinction_enabled)
//!   LitMaterial 그리기에도 걸린다. 이 값이 0 이면 재질의 값(LitMaterial::set_shadow_extinction)을 쓴다.
//!   언리얼 툰 프로필 shadow_extinction_coefficient (<https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/ToonProfileStruct>)
//!   "A value of 1 means that exp(-1)=36% of the energy will remain after 1 meter."
//!   specular_scale, rim_scale (기본 1) 은 그 그리기의 하이라이트와 림 배다. (0 이면 없음, 재질마다의 세기)
//!   normal_texture 는 접선 공간 노멀 맵이다. (RGB = 노멀 x 0.5 + 0.5, 접선 틀은 화면 미분으로 셈하니 모형에 접선 어트리뷰트가 없어도 된다) normal_texture 는 색 자료가 아니니 ToonTextureOptions 의 is_color_data 를 false 로 짓는다. create_compressed_texture 로 지은 BC5(빨강과 초록)면 xy 에서 z 를 되살린다. normal_scale (기본 1) 은 맵 노멀의 xy 배다. (0 이면 모형 노멀 그대로, glTF normalTexture.scale 과 같은 셈)
//!   box_projection_scale (기본 0 이면 끔) 를 주면 바탕색과 노멀 맵을 모형 좌표의 상자 투영(면 노멀이 가장 큰 축의 나머지 두 좌표 x 값)으로 읽는다. UV 없는 모형용. (유니티 Triplanar, 언리얼 WorldAlignedTexture)
//!   minimum_brightness (기본 0) 는 빛을 받는 몸 색의 밝기 바닥이다. 확산 몫을 바탕색 x 그 값 아래로 내리지 않아 그늘이 새까맣게 가라앉지 않는다. (lilToon 의 明るさの下限, 유니티 툰 셰이더의 최소 밝기와 같은 뜻) 하이라이트, 림, 빛남은 그 위에 그대로 더한다. 0 이면 화면이 그대로다.
//!   maximum_brightness (기본 0 이면 끔) 는 그 천장이다. 확산 몫을 바탕색 x 그 값 위로 올리지 않아 센 빛에 하얗게 날지 않는다. (채널마다, 확산 = 바탕색 x clamp(빛, minimum_brightness, maximum_brightness), lilToon 의 明るさの上限)
//!   하이라이트, 림, 빛남은 그 위에 그대로 더한다. 0 보다 큰 값을 준 그리기만 기능 비트 maximumBrightness 로 그 셈을 넣은 몸 변형으로 그린다. (0 이면 셈이 없다)
//!   mask_texture 는 텍셀마다 R 을 하이라이트, G 를 림, B 를 매트캡 세기에 곱하는 마스크다. (유니티 툰 셰이더의 High Color Mask, Rim Light Mask, MatCap Mask 를 한 장에 묶음) mask_texture 는 색 자료가 아니니 ToonTextureOptions 의 is_color_data 를 false 로 짓는다.
//!   UV 는 노멀 맵과 같다. (uv_transform 을 건 UV, 상자 투영이면 상자 UV) 마스크를 주지 않은 그리기는 기능 비트로 샘플러와 셈이 프로그램에서 빠져 화면과 비용이 그대로다.
//!   A 는 그늘 경계 옮김이다. shade_grade_strength (기본 0 이면 끔) 를 주면 (A x 2 - 1) x shade_grade_strength 를 shade_offset 처럼 빛을 받는 몫에 더한다. (0.5 는 그대로, 밝을수록 빛 쪽, 해, 채움 빛, 점광 모두)
//!   (유니티 툰 셰이더의 Shading Grade Map, lilToon 의 AO マップ, 언리얼 툰 프로필의 diffuse_ramp_offset_texture 와 같은 셈) mask_texture 와 0 보다 큰 값을 함께 준 그리기만 기능 비트 shadeGrade 로 그 셈을 넣은 몸 변형으로 그린다.
//!   shade_color_texture 는 그늘 색 텍스처다. (sRGB 색 자료, UV 는 노멀 맵과 같다) shade_color_blend (ToonShadeColorBlend::Multiply 기본이면 바탕색 x 텍셀, Replace 면 텍셀) 로 그늘 쪽 바탕색을 정하고 해를 받는 몫으로 바탕색과 섞는다.
//!   해를 다 받는 밝은 면은 바탕색 그대로다. (유니티 툰 셰이더의 1st Shade Map, 길티기어 Xrd 의 틴트 텍스처, lilToon 의 그늘 색 텍스처) 그 뒤 빛 셈은 그대로라 그늘 단 색이 다시 곱해진다.
//!   Replace 로 유니티 툰 셰이더처럼 그림 색을 그대로 보이려면 그늘 램프의 그늘 단 색을 밝게 둔다. (set_shade 의 색, set_shade_ramp)
//!   face_shadow_texture 는 얼굴 그림자 맵이다. (R 이 문턱, 빛이 face_right 쪽에서 올 때를 그린 것, 색 자료가 아니니 ToonTextureOptions 의 is_color_data 를 false 로, 거리장처럼 매끈하게 그린 것을 권함)
//!   얼굴은 노멀로 해 그늘을 셈하지 않고, 해 방향을 머리의 수평면에 내려 앞에서 얼마나 돌았는지(앞 0, 옆 0.5, 뒤 1)를 문턱과 견줘 문턱이 크면 빛, 작으면 그늘로 손그림 모양대로 낸다.
//!   해가 왼쪽이면 u 를 1 - u 로 뒤집어 읽으니 얼굴 UV 는 u = 0.5 를 두고 좌우 대칭이어야 한다. (하이파이 러시, 명조의 얼굴 그림자, 언리얼 툰의 거리장 램프 오프셋)
//!   face_forward [x, y, z] (월드, 기본 [0, 0, 1]) 는 머리 앞, face_right [x, y, z] (월드, 기본 [1, 0, 0]) 는 얼굴 UV 의 u 가 커지는 쪽이다. face_shadow_softness (기본 0.02) 는 문턱 경계의 부드러움이다.
//!   해의 램프 자리와 받는 몫만 바뀌고 채움빛, 점광, 그림자 맵은 그대로다. 뼈대 캐릭터는 모형 행렬이 아니라 머리 뼈가 도니 게임이 머리 뼈의 앞과 오른쪽(월드)을 그리기마다 준다.
//!   hair_highlight_strength, hair_highlight_secondary_strength (기본 0 이면 끔) 를 주면 머리카락 이방성 하이라이트 두 겹을 더한다. (Kajiya-Kay 셈에 Scheuermann 의 접선 옮기기, 붕괴3rd 의 두 겹, 문턱 0.5 의 툰 띠)
//!   접선은 노멀 맵과 같은 화면 미분 틀에서 머리카락 결을 따라 UV 의 v 쪽(hair_tangent_axis ToonHairTangentAxis::V, 기본, 원본 "v")이나 u 쪽(ToonHairTangentAxis::U, 원본 "u")이다. (모형에 접선 어트리뷰트가 없어도 된다, UV 는 노멀 맵과 같다)
//!   첫째 겹은 hair_highlight_color [r, g, b] sRGB (기본 흰색), hair_highlight_exponent (기본 80), hair_highlight_shift (기본 0.1, 접선을 노멀 쪽으로 옮겨 띠를 결을 따라 옮김)이다.
//!   둘째 겹은 hair_highlight_secondary_color (기본 [1, 0.9, 0.8]), hair_highlight_secondary_exponent (기본 20), hair_highlight_secondary_shift (기본 -0.1)이다. hair_highlight_feather (기본 0.1) 는 띠 경계의 부드러움이다.
//!   hair_shift_texture 는 R 을 텍셀마다 두 겹의 이동에 더하는 잡음이다. (0 ~ 1 을 -0.5 ~ 0.5 로, is_color_data false) 해의 받는 몫과 해 빛색을 곱해 하이라이트에 더하니 specular_scale 과 마스크 텍스처의 R 이 같이 곱해진다.
//!   control_texture 는 채널마다 다른 값을 묶은 컨트롤 텍스처다. (색 자료가 아니니 is_color_data false, UV 는 노멀 맵과 같다) R 은 머리카락 하이라이트 이동 잡음, G 는 램프 줄 고르기(ramp_row_from_control), B 는 시차 높이(is_parallax_height_from_control), A 는 디졸브 마스크(dissolve_mode Mask)다.
//!   hair_shift_scale (기본 0 이면 끔) 은 R 잡음의 배다. (0 ~ 1 을 (R - 0.5) x 배로, 1 이면 hair_shift_texture 와 같은 화소) hair_shift_texture 는 control_texture 의 R 과 hair_shift_scale 1 과 같다.
//!   control_texture 를 주면 hair_shift_texture 는 쓰지 않는다. (한 유닛을 같이 쓴다, 유니티 HDRP Mask Map 처럼 채널을 한 장에 묶는 꼴)
//!   그늘 색 텍스처, 얼굴 그림자 맵, 머리카락 하이라이트를 주지 않은 그리기는 기능 비트로 샘플러와 셈이 프로그램에서 빠져 화면과 비용이 그대로다.
//!   ramp_row (기본 0) 는 여러 줄 램프 텍스처(빛 묶음 set_ramp_texture_with_options 의 row_count)에서 이 그리기가 읽을 확산 줄이다. (0 부터, 확산 줄 수 - 1 로 막는다, 반사 줄이 있으면 반사도 같은 줄)
//!   ramp_row_from_control (기본 false) 이 true 고 control_texture 를 주면 텍셀마다 G x (확산 줄 수 - 1) 을 반올림한 줄을 읽는다. (ramp_row 대신, 피부, 옷, 머리카락을 한 재질에서 다른 램프로, 붕괴3rd 의 Multi-Channel 2D Ramp)
//!   한 줄 램프 텍스처나 램프 텍스처가 없는 빛 묶음이면 두 꼴 모두 화면에 닿지 않는다. 확산 줄이 둘 이상이거나 반사 줄이 있는 빛 묶음만 빛 기능 비트 rampRows 로, G 로 고르는 그리기만 기능 비트 rampRowControl 로 그 셈을 넣은 몸 변형으로 그린다.
//!   specular_ramp_offset_strength (기본 0) 는 반사 램프 좌표 옮김 세기다. 반사 램프(빛 묶음 set_specular_ramp 나 램프 텍스처의 반사 줄)를 쓰는 빛 묶음에서 mask_texture 의 A 를 (A x 2 - 1) x 세기로 블린 퐁 값에 더해 램프를 읽는다.
//!   (언리얼 툰 프로필의 specular_ramp_offset_texture, A 는 shade_grade_strength 와 같은 채널이다) 반사 램프를 쓰지 않는 빛 묶음이면 화면에 닿지 않는다.
//!   vertex_shade_offset_channel (ToonVertexDetailChannel 의 X, Y, Z, W, 기본 None 이면 끔) 을 주면 꼭짓점 무늬 칸(vertexDetail)의 그 채널 c 로 (c x 2 - 1) x vertex_shade_offset_scale (기본 1) 을
//!   shade_offset 처럼 빛을 받는 몫에 더한다. (0.5 는 그대로, 해, 채움 빛, 점광 모두, 길티기어 Xrd 의 꼭짓점 색 문턱)
//!   vertex_diffuse_channel (기본 None 이면 끔) 을 주면 k = mix(1, 그 채널, vertex_diffuse_strength (0 ~ 1, 기본 1)) 로 해를 받는 몫(그림자를 곱하기 전) c 를 mix(1, c, k) 로 바꾼다.
//!   (k 가 0 이면 늘 밝음, 붕괴3rd 의 꼭짓점 색 마스크로 얼굴 확산 줄이기, 얼굴 그림자 맵을 준 그리기는 얼굴 문턱으로 정한 몫에 건다) 채움 빛과 점광은 그대로다.
//!   무늬 칸은 ToonPartOptions::detail, MeshBuilder::write_vertex_details, read_glb_arrays_with_options 의 ToonVertexColorUsage::Detail(COLOR_0 의 RGBA) 로 담는다.
//!   무늬 칸을 쓰는 셰이더 조각(머티리얼)의 모형에는 이 채널을 고르지 않는다. 채널을 고른 그리기만 기능 비트 vertexShade 로 그 셈을 넣은 몸 변형으로 그린다. (문턱 배 0, 확산 세기 0 은 끈 것)
//!   sun_direction_override [x, y, z] (기본 None 이면 끔, 빛이 나아가는 쪽) 를 주면 그 그리기의 해 방향을 덮는다. 해의 확산, 하이라이트, 머리카락 하이라이트, 림, 림 그늘, 얼굴 그림자 맵이 덮은 방향을 쓰고 해 그림자 맵은 진짜 해 그대로다.
//!   sun_direction_space (ToonSunDirectionSpace::Object 기본이면 모형 행렬의 3x3 을 곱함, View 면 카메라 공간, World 면 월드) 로 방향을 읽어 모형이나 카메라가 돌아도 같은 쪽을 밝게 둔다.
//!   sun_direction_blend (ToonSunDirectionBlend::Replace 기본이면 덮은 방향, Add 면 장면 해 방향(길이 1)에 덮은 방향(준 길이가 무게)을 더해 정규화) 로 합친다.
//!   (길티기어 Xrd 의 캐릭터마다 빛 방향, 유니티 툰 셰이더의 내장 빛 방향, lilToon 의 ライト方向のオーバーライド, 명조의 캐릭터 빛 파이프라인) 렌더러가 그리기마다 월드 방향으로 셈해 올리고, 준 그리기만 기능 비트 sunOverride 로 그린다.
//!   Object 공간의 그리기는 자동 인스턴싱으로 묶지 않는다. draw_mesh_instanced 는 첫 인스턴스의 행렬, draw_mesh_instance_buffer 는 단위 행렬로 셈한다. (인스턴스마다 돌리지 않는다)
//!   matcap_texture 는 보기 공간 노멀로 읽는 매트캡이다. matcap_strength (기본 1), matcap_blend (ToonMatcapBlend::Multiply 기본, Add)
//!   matcap_blur (기본 0) 는 매트캡을 읽는 밉 단계다. (흐림, 밉을 지은 텍스처(is_mipmapped)만 흐려지고 밉이 없는 텍스처는 0 단계와 같다)
//!   matcap_uv_scale (기본 1) 은 매트캡 UV 의 배다. (가운데 둘레로, 1 보다 크면 텍스처의 가운데 쪽만 읽어 크게 보인다) matcap_uv_rotation (기본 0, 라디안) 은 가운데 둘레로 UV 를 돌린다. (u 쪽에서 v 쪽으로)
//!   is_matcap_roll_stabilized (기본 false) 가 true 면 천사 고리처럼 카메라 기울임만큼 되돌려 돌려 카메라를 기울여도 매트캡이 따라 돌지 않는다. is_matcap_mask_inverted (기본 false) 가 true 면 매트캡 마스크(mask_texture 의 B)를 1 - B 로 쓴다. (마스크가 없으면 매트캡이 없다)
//!   matcap_normal_texture 는 매트캡만 읽는 전용 노멀 맵이다. (접선 공간, is_color_data false, 모형 노멀에 얹고 표면 노멀 맵과 따로) matcap_normal_scale (기본 1) 은 그 xy 배, matcap_normal_uv_transform [u 옮김, v 옮김, u 배, v 배] (기본 [0, 0, 1, 1]) 은 그 UV 옮김이다.
//!   (유니티 툰 셰이더 MatCap 의 Blur Level, Scale, Rotate, Camera Rolling Stabilizer, Inverse MatCap Mask, 전용 노멀 맵) 매트캡 텍스처와 함께 기본값이 아닌 값을 준 그리기만 기능 비트 matcapTransform, matcapNormalTexture 로 그 셈을 넣은 몸 변형으로 그린다.
//!   hatching_texture 는 그늘 쪽에 얹는 해칭 무늬다. (색 자료가 아니니 is_color_data false, 반복으로 짓는다, R 은 밝은 쪽 가까이, G, B, A 차례로 어두운 쪽) 해를 받는 몫 s 를 무늬 값 p(s) 와 hatching_strength (0 ~ 1, 기본 1) 로 섞어 해의 램프 좌표로 쓴다.
//!   p(s) 는 s 가 1 이상이면 1, hatching_levels [r, g, b, a] (기본 [0.75, 0.5, 0.25, 0]) 의 자리에서 R, G, B, A 이고 사이는 선형으로 섞으며 a 아래는 A 다. hatching_scale (기본 1) 은 무늬를 읽는 메인 UV 의 배다.
//!   (언리얼 툰 프로필의 shadow hatching pattern 꼴, 채움 빛과 점광은 그대로) 무늬를 주고 세기가 0 보다 큰 그리기만 기능 비트 hatching 으로 그 셈을 넣은 몸 변형으로 그린다.
//!   parallax_scale (기본 0 이면 끔) 은 시선 방향으로 메인 UV 를 옮기는 시차 배다. (눈의 굴절처럼, 붕괴3rd 의 Eye Refraction, lilToon 의 視差マップ) 옮김은 접선 공간 시선의 xy x (높이 - parallax_offset) x 배이고 parallax_offset 의 기본은 0.5 다.
//!   높이는 1 이고, is_parallax_height_from_control (기본 false) 이 true 고 control_texture 를 주면 그 B 다. 바탕색, 빛남, 노멀 맵, 마스크, 그늘 색, 컨트롤 텍스처, 해칭이 옮긴 UV 를 읽고 데칼은 제 UV 다. 0 이 아닌 배를 준 그리기만 기능 비트 parallax 로 그린다.
//!   emission_scroll [u, v] (초당, 기본 [0, 0]) 와 emission_rotation_speed (초당 라디안, 기본 0) 는 빛남 텍스처 UV 를 흐르게 하고 가운데 (0.5, 0.5) 둘레로 돌린다. is_emission_ping_pong (기본 false) 이 true 면 그 시간을 0 에서 1 로 갔다 0 으로 2 초마다 접는다.
//!   emission_color_shift [r, g, b] sRGB 와 emission_color_shift_speed (초당 라디안, 기본 0 이면 끔) 는 빛남 색에 mix(1, 색, 0.5 + 0.5 sin(시각 x 속도)) 를 곱한다. emission_view_shift [r, g, b] sRGB 와 emission_view_shift_amount (0 ~ 1, 기본 0 이면 끔) 는 가장자리일수록 그 색을 곱한다.
//!   시각은 Renderer3D::set_frame_time 의 frame_time 이다. (유니티 툰 셰이더의 Emission 애니메이션, 바탕색 UV 는 그대로) 흐름, 돌림, 시간 색, 시점 색 가운데 하나라도 켠 그리기만 기능 비트 emissionAnimation 으로 그린다.
//!   ToonMaterial 의 uv_motion (ToonUvMotion, set_uv_motion) 은 바탕 UV 의 움직임이다. 배를 건 UV 를 pivot (기본 [0.5, 0.5]) 둘레로 rotation (라디안, 기본 0, u' = cos u + sin v, v' = -sin u + cos v) 만큼 돌린 뒤 uv_transform 의 옮김을 더한다.
//!   mask_texture (is_color_data false) 는 배만 건 UV 로 읽은 R 을 돌림과 옮김에 곱하는 마스크다. axes [U 축 u, U 축 v, V 축 u, V 축 v] (기본 [1, 0, 0, 1]) 는 꼭짓점 UV 에 옮김이 이미 구워진 모형에서 돌림이 볼 두 축이다. (VRM MToon 의 UV Animation)
//!   바탕색, 빛남, 노멀 맵, 마스크, 그늘 색, 컨트롤 텍스처, 해칭과, 껍데기 바깥선의 텍스처, 알파 시험 그림자와 선의 판의 알파 시험이 같이 움직인다. 데칼, 라이트맵, 디졸브는 제 UV 그대로고 상자 투영에는 걸리지 않는다. 준 그리기만 기능 비트 uvMotion 으로 그린다.
//!   outline_color [r, g, b, a] sRGB 는 그 그리기의 껍데기 바깥선 색 (None 이면 set_outline_color), outline_width_scale (기본 1) 은 지은 굵기의 배다.
//!   outline_offset_z (기본 0) 는 껍데기를 카메라에서 먼 쪽으로 미는 월드 길이다. (몸 앞으로 비치지 않게, 유니티 툰 셰이더의 Offset Z)
//!   outline_vertex_depth_scale (기본 1, 0 이면 끔) 은 껍데기 점마다의 깊이 밀기(MeshBuilder 의 add_part_with_outline_depth_offsets, GLB 의 outline_depth_from_vertex_color 로 지은 outline_depth_data)에 곱해 outline_offset_z 에 더하는 배다.
//!   안쪽 선의 점을 민 모형은 그 선이 몸 뒤로 묻혀 바깥 윤곽만 남는다. (CEDEC 2024 의 꼭짓점 깊이 밀기, 깊이 밀기가 있는 모형만 바깥선 갈래 outlineVertexDepth 로 그린다)
//!   outline_width_texture (is_color_data false) 는 바깥선 굵기 텍스처다. 껍데기 점의 UV 에 uv_transform 을 걸어 정점 셰이더가 R 을 읽어 굵기 배에 곱한다. (0 인 곳은 선이 없다, 유니티 툰 셰이더의 Outline Width Map)
//!   outline_color_texture (색 자료) 는 바깥선 색 텍스처다. 같은 UV 로 읽은 rgb 를 선 색에 곱한다. (lilToon 의 아웃라인 색 텍스처)
//!   outline_base_color_blend (0 ~ 1, 기본 0 이면 끔) 는 몸의 바탕색(껍데기 점의 꼭짓점 색 x 인스턴스 틴트 x base_color_texture, tint_color 와 tint_amount 는 몸과 같이)을 선 색에 섞는 몫이다.
//!   outline_base_color_mode (ToonOutlineBaseColorMode, 기본 Multiply) 가 Multiply 면 선 색 x mix(1, 바탕, 몫), Replace 면 mix(선 색, 바탕 x outline_base_color_scale (0 이상, 기본 1), 몫) 이다. 색 텍스처는 그 뒤 곱한다.
//!   선형 색 공간은 선형 값, 감마 색 공간은 sRGB 값으로 셈하고 해 빛색 곱은 그대로다. 껍데기 점의 색과 UV 는 MeshBuilder 와 GLB 읽기가 몸에서 베낀다. (outline_color_data, outline_uv_data)
//!   셋 가운데 하나라도 켠 그리기만 그 바깥선 갈래(outlineWidthTexture, outlineColorTexture, outlineBaseColor)를 넣은 바깥선 프로그램으로 그린다. (끈 그리기는 지금 바깥선 그대로, ToonRenderer::read_outline_program_sources)
//!   dissolve_mode (ToonDissolveMode, 기본 None 이면 끔) 와 dissolve_amount (0 ~ 1, 기본 0) 는 디졸브다. 모형이 녹아 사라지거나 나타난다. (진행 0 은 그대로, 1 은 모두 녹는다, lilToon 의 Dissolve)
//!   디졸브 값 v 가 진행보다 작은 곳부터 녹는다. Mask 는 control_texture 의 A (다른 채널과 같은 UV, 시차는 빼고, 주지 않으면 흰색이라 진행 1 에서만 녹는다), Uv 는 UV, Position 은 모형 자리를 dissolve_origin (기본 [0, 0, 0], Uv 는 x, y 만) 에서
//!   dissolve_direction (기본 [0, 1, 0], Uv 는 x, y 만, 길이가 v 0 에서 1 까지의 거리, 길이 0 이면 기본값) 쪽으로 잰 몫 dot(자리 - 원점, 방향) / dot(방향, 방향) 이다. UV 는 정점의 UV 그대로다. (uv_transform 은 Mask 만 건다)
//!   모형 자리와 UV 는 모프, 머티리얼 정점 조각, 뼈대를 걸기 전의 처음 값이다. (움직이는 캐릭터에서도 무늬가 표면에 붙어 있고 몸, 바깥선, 그림자, 선의 판의 녹은 경계가 맞는다)
//!   dissolve_noise_strength (0 이상, 기본 0) 는 v 에 더하는 값 잡음의 세기((잡음 - 0.5) x 세기), dissolve_noise_scale (기본 8) 은 잡음 자리(Mask 와 Uv 는 UV, Position 은 모형 자리)의 배다.
//!   dissolve_feather (0 이상, 기본 0.01) 는 녹는 경계의 부드러움이다. 남김은 smoothstep(진행 - 부드러움, 진행 + 부드러움, v) 이고, 불투명한 그리기는 0.5 에서 끊고 비치는 그리기는 불투명도에 곱한다.
//!   dissolve_edge_width (0 이상, 기본 0.05) 안은 바탕색을 dissolve_color ([r, g, b] sRGB, 기본 흰색, 틴트가 물들이지 않는다) 쪽으로 섞고 빛남에 그 색 x dissolve_emission (선형 배, 0 이상, 기본 1) 을 더한다. (진행에서 가장 세고 진행 + 경계 폭에서 0)
//!   껍데기 바깥선, 해와 점광과 스포트라이트의 그림자, 화면 공간 바깥선과 모서리 어둠이 읽는 선의 판도 같은 자리에서 녹는다. 알파 시험과 LOD 교차 페이드와 같이 켜면 저마다 버린다. (알파 시험은 디졸브를 곱하기 앞의 불투명도로)
//!   그림자를 바뀔 때만 다시 그리는 방식(ShadowUpdateMode::OnChange)은 녹는 자리를 정하는 값(모드, 진행, 부드러움, 원점, 방향, 잡음, 마스크)이 바뀌면 다시 그린다. 디졸브를 켠 그리기만 갈래 dissolve 를 넣은 프로그램으로 그리고 끈 그리기는 그대로다. (툰과 LitMaterial, UnlitMaterial 이 모두 같은 값으로 녹는다)
//!   angel_ring_texture 는 천사 고리 텍스처다. u 는 보기 공간 노멀의 x, v 는 2 번 UV 의 y 와 보기 노멀의 y 를 angel_ring_offset_v (기본 0.3) 로 섞은 것이다. (유니티 툰 셰이더의 Angel Ring)
//!   angel_ring_color [r, g, b] (선형 배, 기본 흰색), angel_ring_offset_u (0 ~ 0.5, 기본 0), is_angel_ring_alpha (기본 false 면 더하고 true 면 텍스처 알파로 덮는다)
//!   천사 고리 UV 는 카메라 기울임만큼 되돌려 돌린다. (read_camera_roll, 유니티 툰 셰이더의 Camera Rolling Stabilizer, 카메라를 기울여도 고리는 머리에 붙어 있다)
//!   morph_weights 는 모프 타깃 가중치다. (타깃 차례의 수 배열, 주지 않으면 모형의 기본 가중치, 아래 모프 타깃)
//!   line_id, has_screen_outline, has_crease_line 은 ToonDrawQueue 가 화면 공간 바깥선에, depth_rim_strength 는 후처리의 깊이 림(PostProcessStack::set_depth_rim)에, screen_reflection 은 화면 공간 반사(PostProcessStack::set_screen_reflection)에 넘기는 값이다. (렌더러는 읽지 않는다)
//!   world_offset [x, y, z] 는 모형 행렬 앞에 거는 f64 월드 옮김이다. (월드 = 옮김 x 모형 행렬, 큰 좌표의 자리를 f32 행렬 밖에 든다, draw_mesh_instanced 는 인스턴스마다 ToonInstance::world_offset 도 받는다)
//!   행렬에는 그 옮김에서 가까운 자리만 두고 큰 자리는 world_offset 에 준다. (언리얼 5 큰 월드 좌표의 타일 자리와 상대 행렬 꼴) 영구 인스턴스 버퍼는 버퍼의 자리 전체에 건다.
//! - 카메라 상대 렌더링: set_camera_relative_rendering(true) 면 GPU 에 올리는 보기, 모형 행렬, 빛 자리, 그림자 행렬을 렌더 원점(get_render_origin)을 뺀 값으로 올린다. (유니티 HDRP 의 카메라 상대 렌더링)
//!   begin_frame_with_camera 는 카메라 눈(Camera3D::get_eye_position, f64)이 원점이고 보기는 돌림만 남긴 것(Camera3D::get_relative_view_projection_matrix)이다.
//!   begin_frame_with_matrices 는 받은 보기 행렬에서 뽑은 눈이 원점이다. 해 그림자 패스는 ShadowMap 의 초점, 점광 그림자 칸은 그 빛의 자리가 원점이다.
//!   빼기는 f64 로 하고 f32 로 줄이므로 원점에서 10^6, 10^7 떨어진 장면도 원점 둘레의 장면처럼 그린다. (모형 자리는 world_offset 을 주어야 f64 로 든다)
//!   셰이더 조각이 읽는 surface.worldPosition 과 vertex.modelMatrix 는 렌더 원점에서 잰 자리다. 절대 월드 자리가 필요한 조각은 get_render_origin 을 머티리얼 유니폼으로 넘겨 더한다.
//!   기본은 꺼짐이다. (켜면 원점 둘레에서도 행렬 셈의 차례가 달라 화소가 조금 다를 수 있다) begin_frame_with_render_origin(보기와 투영, 렌더 원점) 으로 원점을 바로 줄 수도 있다. (원본 beginFrame 의 둘째 인자)
//! - 바깥선 껍데기(inverted hull): MeshBuilder 가 지은 껍데기의 바탕 자리와 미는 쪽(지은 굵기, 같은 자리의 노멀을 평균한 쪽)을 올리고, 셰이더가 outline_width_scale 만큼 밀어 뒷면만 그린다.
//!   set_outline_distance_scale(기준 거리, 가장 작은 배, 가장 큰 배) 를 주면 카메라까지의 거리 / 기준 거리 를 굵기에 곱해 화면 굵기를 맞춘다. (원근만)
//!   set_outline_fade_distance(가까운 거리, 먼 거리) 를 주면 모형의 자리에서 카메라까지가 먼 거리에 다가갈수록 굵기가 0 이 된다. (smoothstep, 유니티 툰 셰이더의 Nearest, Farthest Distance)
//!   껍데기 색은 빛 묶음의 outline 빛 색 쓰기가 켜져 있으면(기본) 해의 색을 곱한다. (세기가 1 이상이면 세기로 나눈 색, 유니티 툰 셰이더 바깥선과 같다)
//! - 뼈대: write_skin_pose 가 셈한 본 행렬을 draw_mesh 에 넘긴다. (TOON_MAXIMUM_JOINTS 까지, 엔진 SkinnedModelRenderer 와 같은 96)
//! - 모프 타깃(블렌드 셰이프, glTF morph targets): 배열의 morph_targets(read_glb_arrays 가 glTF 타깃의 위치와 노멀 델타를 읽고, 코드로는 MeshBuilder::add_morph_targets)를 create_mesh 가 실수 텍스처로 올리고,
//!   그리기 꼴의 morph_weights(타깃 차례의 가중치, 주지 않으면 모형의 기본 가중치 ToonMesh::get_morph_weights)로 건다. 이름의 차례는 get_morph_target_index 로 찾는다. (TOON_MAXIMUM_MORPH_TARGETS 까지)
//!   몸, 바깥선 껍데기, 그림자 깊이(해와 점광 아틀라스), 깊이 먼저 그리기, 화면 공간 바깥선의 선의 판(모서리 어둠이 읽는 판)이 모두 같은 모프를 뼈대보다 먼저 건다. (TOON_MORPH_GLSL, 엔진 MORPH_GLSL 과 같은 셈)
//!   바깥선 껍데기는 몸 꼭짓점의 위치 델타만 받고 미는 쪽(지은 굵기의 쪽)은 그대로다. (껍데기가 이음매에서 갈라지지 않는다, 유니티 툰 셰이더가 꼭짓점 색이나 접선에 구운 바깥선 노멀을 쓰는 것과 같다)
//!   모형에 모프 타깃이 없거나 쓰는 가중치가 모두 0 이면 모프를 넣기 전과 같은 프로그램으로 그려 화면과 비용이 그대로다. 모프 가중치를 준 그리기는 자동 인스턴싱으로 묶지 않는다.
//! - GPU 인스턴싱: draw_mesh_instanced 로 같은 모형 여럿을 인스턴스마다 행렬과 틴트로 한 번에 그린다. (몸과 바깥선 모두, 그릴 때마다 걸러서 올림)
//! - 셰이더를 든 재질(LitMaterial, SkinMaterial, UnlitMaterial, MeshMaterial 을 지은 게임 재질)을 mesh_material 에 주면 툰 대신 그 재질의 셰이더로 몸과 그림자 깊이를 그린다. (바깥선 껍데기는 없다)
//!   빛 묶음의 장면 빛(해, 반구, 채움 빛, 점광과 스포트라이트, 안개)과 해 그림자, 점광 그림자, 모서리 어둠을 툰과 같이 받고, 그림자도 같이 드리운다. 툰 빛 반응(그늘 띠, 램프, 림, 매트캡)과 툰 텍스처 칸은 읽지 않는다.
//!   그리기 꼴의 tint_color, tint_amount, emissive_color, alpha, uv_transform, color_scale, soft_edge, blend_mode, alpha_cutoff, is_alpha_ignored, cull_mode, textures, light_set, joint_matrices, morph_weights, lod_fade, receives_shadow, receives_character_shadow, shadow_extinction 은 그대로 걸린다.
//!   오래 두는 인스턴스는 create_instance_layout 과 create_instance_buffer 로 영구 버퍼를 짓고 draw_mesh_instance_buffer 로 그린다. (버퍼 전체의 경계로 통째 거름, 머티리얼 정점 조각이 사용자 어트리뷰트를 읽음)
//!   고칠 때는 update_instance_buffer(전체) 나 update_instance_buffer_range(일부, bufferSubData). 몸, 바깥선 껍데기, 그림자, 화면 공간 바깥선의 선의 판이 같은 GPU 버퍼를 같이 쓴다.
//! - 화면 밖 거르기: 모형의 경계 구를 보기와 투영의 절두체에 대어 밖이면 그리지 않는다. (인스턴스는 하나씩 걸러 남은 것만 올린다)
//! - 그림자: 엔진 ShadowMap 에 begin_shadow_pass 와 draw_mesh 로 드리우고, set_shadow 로 받는다. (3x3 PCF, 치우침은 ShadowMap::set_bias 의 텍셀 단위 값에 텍셀 크기와 기울기를 곱한다)
//!   캐릭터만 담는 촘촘한 칸(ShadowMap::set_character_shadow_enabled)은 begin_character_shadow_pass 와 draw_mesh 로 드리우고, 그리기 꼴 receives_character_shadow 를 켠 그리기가 받는다. (해 그림자와 같은 텍스처의 다른 칸이라 샘플러가 늘지 않는다)
//!   점광과 스포트라이트 그림자는 ShadowAtlas 에 begin_shadow_atlas_pass, 칸마다 set_shadow_atlas_tile 과 draw_mesh 로 드리우고, set_local_shadows 로 받는다. (점광은 큐브 여섯 칸, 스포트라이트는 원근 한 칸)
//!   그 빛의 받는 몫에 그림자를 곱해 그늘 램프에 넣는다. (해와 같은 꼴) casts_shadow 가 true 인 점광만 칸을 받는다. (SHADOW_ATLAS_MAXIMUM_LIGHTS 까지)
//!   그림자를 받지 않을 때도 두 그림자 유닛에 1x1 비교 깊이 텍스처를 묶는다. (sampler2DShadow 유닛에 깊이 텍스처가 없으면 맥 드라이버가 알리고, 색 텍스처가 묶여 있으면 WebGL 이 그리기를 거부한다)
//! - HDR: set_hdr_output(true) 면 감마를 걸지 않은 선형 색을 낸다. 실수 렌더 타겟(ToonPostProcess)에 그리고 블룸과 톤매핑으로 마무리한다.
//! - 사용: create_mesh(gl, arrays) → 매 프레임 begin_frame(gl, 보기와 투영) → draw_mesh / draw_mesh_instanced → end_frame(gl) → 다 쓰면 delete_mesh.
//!   begin_frame 이 앞의 그리기 상태(섞기, 깊이, 면 가리기, 프로그램, 버텍스 어레이)를 적어 두고 깊이 시험과 면 가리기를 켜며, end_frame 이 적어 둔 상태로 돌린다.
//!   (엔진 2D 그리기 사이에 끼울 때, 그 전에 Graphic 의 묶음을 내보낸다)
//!   begin_frame_with_matrices(gl, 보기, 투영) 는 두 행렬로 시작한다. (직교 원 행렬 카메라) 카메라의 자리와 보기 돌림(하이라이트, 림, 소프트 엣지, 매트캡)은 보기와 투영에서 읽는다.
//! - 프로그램마다 프레임 값(보기와 투영, 카메라, 그림자, HDR)과 빛 묶음은 바뀔 때만 올린다. 그리기마다 바뀌는 값(모형 행렬, 틴트, 텍스처)만 매번 올린다.
//! - read_program_sources 로 ShaderWarmer 에 넘길 기본 소스를, read_material_program_sources(머티리얼, 인스턴스 꼴, 모서리 어둠, 색 공간, 모프) 로 그 프로그램의 소스를 준다. (원본은 한 함수에 선택 인자)
//! - 노드 사각형 안에 그리기: set_screen_rect(x, y, 너비, 높이) 를 주면 begin_frame 이 보기와 투영의 클립 공간을 그 사각형으로 옮기고 가위로 밖을 자른다.
//!   사각형은 begin_frame 때의 뷰포트(보통 드로잉 버퍼 전체) 안의 픽셀이고 왼쪽 위가 원점이다. 화면 밖 거르기는 옮기기 전의 절두체로 한다. end_frame 이 가위를 푼다.
//! - begin_frame_with_camera(Camera3D) 는 카메라의 보기와 투영으로 begin_frame 을 부른다. 2D 표시(Camera3D::project_to_view)와 같은 카메라를 쓴다.
//! - draw_mesh_outline 은 바깥선 껍데기만 그린다. (ToonDrawQueue 가 불투명한 몸을 다 그린 뒤 바깥선을 몰아 그릴 때, 그린 수는 세지 않는다)
//! - ToonDrawOptions 의 casts_shadow 와 casts_character_shadow 는 ToonDrawQueue::draw_shadows 만 읽는다. is_body_drawn 이 false 면 바깥선만 그린다. (원본은 꼴 객체에 이름으로 단다)
//! - 텍스처: create_texture(gl, 너비, 높이, RGBA 바이트, ToonTextureOptions) 로 짓는다. UV (0, 0) 이 그림의 왼쪽 위다. (glTF 와 같음)
//!   GPU 압축 텍스처(KTX2 의 BC, ASTC, ETC2)는 create_compressed_texture 로 풀지 않고 올린다. (create_texture_async 도 KTX2 바이트를 받는다)
//! - 색 공간: new_with_options 의 ToonRendererOptions::color_space(기본은 엔진의 EngineConfiguration::color_space, 엔진이 없으면 Gamma)로 정하고 바뀌지 않는다. (get_color_space)
//!   Gamma(기본): 넘기는 색과 색 텍스처는 sRGB 이고 바탕색, 틴트, 데칼은 sRGB 로 곱하고 섞은 뒤 pow(색, 2.2) 로 선형으로 바꿔 빛을 셈한다. 화면에 낼 때 pow(1 / 2.2) 를 건다.
//!   Linear: 색 텍스처를 sRGB 형식으로 올려 GPU 가 선형으로 풀고, 넘기는 색은 sRGB 표준 곡선으로 선형으로 바꿔 곱하고 섞는다. 화면에 낼 때 같은 곡선으로 sRGB 로 바꾼다.
//!   셰이더 소스마다 #define VANILLA_COLOR_SPACE_LINEAR 1 이 들어간다. (ToonPostProcess, ToonScreenOutline 도 같은 값으로 짓는다)
//! - 텍스처 유닛: 점광 그림자 아틀라스 0, 램프 1, 매트캡 2, 해 그림자 3, 바탕색 4, 빛남 5, 데칼 6, 천사 고리 7, 머티리얼 8 ~ 15, 모서리 어둠 16, 모프 타깃 22(정점 셰이더), 매트캡 전용 노멀 맵 23(그 갈래를 넣은 몸만), 해칭 무늬 24(그 갈래를 넣은 몸만, 시차 높이는 컨트롤 텍스처 21 의 B). 유닛 0 의 묶음은 begin_frame 이 적어 두고 end_frame 이 돌린다.
//!   몸 조각 셰이더 하나가 쓰는 샘플러는 TOON_MAXIMUM_SOLID_SAMPLERS(16, GL 3.3 과 WebGL2 의 MAX_TEXTURE_IMAGE_UNITS 최솟값) 안이어야 한다. 머티리얼 텍스처(유니폼 조각의 sampler 선언)와 그 그리기가 켠 내장 샘플러를 더해
//!   넘는 그리기는 기기와 상관없이 짓지 않고 건너뛰며(그림자, 바깥선, 몸) 엔진 오류 길로 무엇이 몇 개인지 한 번 알린다. 모든 갈래를 켠 몸은 내장 13 개(모서리 어둠이면 14 개)라
//!   그 몸이 넘는 머티리얼은 몸을 그리기마다 켠 갈래만 지어 그린다. (read_toon_solid_sampler_count 로 미리 센다)
//!   유닛마다 묶인 텍스처가 같으면 묶지 않고, 고른 유닛도 그리기마다 0 으로 되돌리지 않는다. (고른 유닛은 end_frame 이 돌린다, 단계 콜백과 on_before_draw 에는 유닛 0 을 고른 채 넘긴다)
//! - 모서리 어둠: set_ambient_occlusion_texture(ToonPostProcess::draw_ambient_occlusion 의 결과, 직접 빛 몫) 를 건 동안 몸은 TOON_AMBIENT_OCCLUSION 을 정의한 몸 프로그램으로 그린다.
//!   set_ambient_occlusion_color(색, 다중 반사) 는 가린 곳의 색이다. 처음 값(검정, 다중 반사 끔)이 아니면 빛 기능 비트 ambientOcclusionColor 로 그 셈을 넣은 몸 변형으로 그린다. (툰 몸과 LitMaterial)
//!   (원점과 직접 빛 몫은 프레임 블록 ToonFrame 의 칸 ambientOcclusionOrigin, ambientOcclusionDirectLightingStrength 로 올린다, 원본과 같다)
//! - 2 번 UV: 배열에 uv1_data 가 있으면 vertexUv 가 (UV, 2 번 UV) 넷이다. 셰이더 조각은 ToonSurface.uv1 로 읽는다. (없으면 (0, 1))
//! - 빛 색 쓰기(set_light_color_usage), 그늘 쪽 림(set_shade_rim_light), 빛 세기 막기(set_light_intensity_limited)는 빛 묶음(ToonLightSet)에 둔다.
//! - 림 그늘(set_rim_shade)은 가장자리의 확산을 그늘처럼 어둡게, 역광(set_backlight)은 해가 뒤에 있을 때 가장자리에 빛을 더한다. 켠 빛 묶음만 빛 기능 비트 rimShade, backlight 로 그 셈을 넣은 몸 변형으로 그린다. (셈은 ToonLightResponse 머리말)
//==============================================================================
mod reachablevariants;

use crate::core::compressedtexture::is_two_channel_texture;
use crate::core::glcontext::GlContext;
use std::cell::{Cell, RefCell};
use crate::core::graphicsdevice::gldevice::HandleTable;
use std::rc::Rc;
use crate::core::qualitysettings::{QualityItem, ShadowFilter};

use crate::core::gluniform::GlUniformF64;

use crate::graphics3d::camera3d::Camera3D;
use crate::graphics3d::hairshadow::{HairShadowTarget, HAIR_SHADOW_STENCIL_BIT};
use crate::graphics3d::jointblock::{joint_block_glsl_source, JointBlockBuffer, MORPH_WEIGHT_VECTOR_COUNT};
use crate::graphics3d::skinnedmodel::MORPH_TARGET_MAXIMUM;
use crate::graphics3d::stencilstate::{CompareFunction, StencilOperation, StencilState};

use crate::base::matrix4::Matrix4;
use crate::core::graphic::{GlBuffer, GlProgram, GlTexture, GlUniformLocation, GlVertexArray};
use crate::core::graphicsdevice::{BufferDescriptor, BufferKind, BufferUpdate, MipmapFilter, SamplerDescriptor, TextureData, TextureDescriptor, TextureFormat, WrapMode};
use crate::core::reachableprogram;
use crate::core::shaderprogram::ShaderProgram;
use crate::graphics3d::environmentlight::{environment_irradiance_glsl, light_probe_irradiance_glsl, lightmap_bilinear_glsl, lightmap_direction_glsl, lightmap_head_glsl, lightmap_plain_glsl, EnvironmentBlockBuffer, ProbeFeatures, ENVIRONMENT_REFLECTION_SAMPLER_NAME, ENVIRONMENT_REFLECTION_TEXTURE_UNIT, LIGHTMAP_DIRECTION_SAMPLER_NAME, LIGHTMAP_DIRECTION_TEXTURE_UNIT, LIGHTMAP_SAMPLER_NAME, LIGHTMAP_SCALE_OFFSET_NAME, LIGHTMAP_SETTINGS_NAME, LIGHTMAP_TEXTURE_UNIT, LIGHT_PROBE_VALUES_NAME, REFLECTION_PROBE_SAMPLER_NAME, REFLECTION_PROBE_TEXTURE_UNIT, REFLECTION_PROBE_VALUES_NAME};
use crate::graphics3d::materialbase::{read_render_queue_value, CullMode, IndirectSource, MaterialBase, MeshMaterial};
use crate::graphics3d::drawqueue3d::read_options_render_queue;
use crate::graphics3d::skinnedmodel::SkinnedModel;
use crate::graphics3d::skinnedmodelmesh::{read_skinned_draw_options, DrawableOptions3D};
use crate::graphics3d::meshshaders::{read_legacy_lit_shader, read_lit_mesh_shader, read_skin_mesh_shader, read_unlit_shader, PLAIN_DRAW_KEYWORD, DISSOLVE_KEYWORD, OPAQUE_ALPHA_KEYWORD, VERTEX_COLOR_KEYWORD, ENCODED_COLOR_TEXTURE_KEYWORD, ENVIRONMENT_REFLECTION_KEYWORD, CHARACTER_SHADOW_KEYWORD, SHADOW_EXTINCTION_KEYWORD, AMBIENT_OCCLUSION_COLOR_KEYWORD, LIGHTMAP_BICUBIC_KEYWORD, LIGHTMAP_DIRECTION_KEYWORD, LIGHTMAP_KEYWORD, REFLECTION_PROBE_BLENDING_KEYWORD, REFLECTION_SHARE_KEYWORD, REFLECTION_PROBE_BOX_PROJECTION_KEYWORD, REFLECTION_PROBE_KEYWORD};
use crate::graphics3d::probecapture::ProbeCaptureView;
use crate::graphics3d::reflectionprobe::{ReflectionProbeGroup, ReflectionProbeSelection};
use crate::graphics3d::skyrenderer::SkyRenderer;
use crate::graphics3d::surfacefield::{lift_surface_fields, rewrite_surface_chunks};
use crate::graphics3d::shader::{read_material_chunk, IndirectMode, Shader, ShaderDescription, ShaderPass, ShaderPassSources, ShaderProgramRequest, ShaderSampler, SHADER_MAXIMUM_SAMPLERS, SHADER_VARIANT_KEY_SCALE};
use crate::graphics3d::shaderprogramcache::{ShaderPendingBuild, ShaderProgramCache, ShaderProgramKey, ShaderProgramPrewarm, ShaderProgramPrewarmSource};
use crate::core::colorspace::{add_color_space_define, read_engine_color_space, ColorSpace};
use crate::graphics3d::shadowregion::{CHARACTER_SHADOW_VERTEX_BODY_ANCHOR, CHARACTER_SHADOW_VERTEX_BODY_GLSL, CHARACTER_SHADOW_VERTEX_HEAD_ANCHOR, CHARACTER_SHADOW_VERTEX_HEAD_GLSL, SHADOW_REGION_GLSL};
use crate::graphics3d::shadowmap::{create_relative_light_view_projection_matrix, create_shadow_depth_sampler, read_shadow_bias, read_shadow_depth_range, read_shadow_filter_radius, read_shadow_filter_settings, local_shadow_glsl, shadow_pcss_glsl, LightBasis, ShadowAtlas, ShadowAtlasLight, ShadowMap, ShadowTarget, DEFAULT_SHADOW_FILTER_SETTINGS, SHADOW_ATLAS_MAXIMUM_LIGHTS, DEFAULT_SHADOW_DEPTH_BIAS, DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS, DEFAULT_SHADOW_NORMAL_BIAS};
use crate::graphics3d::lightenvironment::{LightEnvironment, ReceivedShadowAtlas, ReceivedShadowMap, ToonPointLight, BAKED_FILL_BIT, BAKED_POINT_LIGHT_MASK, BAKED_SUN_BIT};
use crate::graphics3d::lightmap::Lightmap;
use crate::graphics3d::pointlightlist::{self, CellPointLights, InstancePointLightDraw, InstancePointLights, PointLightChoice, PointLightList, PointLightProgramState, POINT_LIGHT_LIST_KEYWORD_BIT, POINT_LIGHT_LIST_UNIFORM_NAME};
use crate::graphics3d::renderer3d::{clear_baked_light_uniforms, float_slice_to_bytes, upload_light_environment, upload_point_lights, DirectPass3D, FrameCamera3D, FrameStatistics3D, Renderer3D, FRAME_BLOCK_BINDING, FRAME_BLOCK_FLOAT_COUNT};
use crate::graphics3d::renderer3d::{bind_block, clear_block_cache, read_uniform_block, BlockCache, DrawBounds, LIGHT_UPLOAD_NO_POINT_DECAY, LIGHT_UPLOAD_NO_POINT_LIGHTS, LIGHT_UPLOAD_NO_POINT_RANGE, LIGHT_UPLOAD_NO_POINT_SPOT, MATERIAL_BLOCK_BINDING};
pub(crate) use crate::graphics3d::renderer3d::MATERIAL_BLOCK_FLOAT_COUNT;
use crate::graphics3d::drawrenderstate::AppliedDrawRenderState;
use crate::graphics3d::renderer3d::{create_on_unit, draw_triangle_range, index_slice_to_bytes, insert_instance_matrix, upload_instance_values, is_mirrored_mesh, read_maximum_scale, upload_texture, ATTRIBUTE_LOCATIONS_3D, INSTANCE_TINT_LOCATION, MORPH_TEXTURE_UNIT};
pub use crate::graphics3d::renderer3d::{read_instance_buffer_sphere, read_outline_vertex_data, read_uv_data, ToonInstanceBounds, ToonInstanceBuffer, ToonMesh, ToonMorphTexture, ToonTextureFuture, ToonTextureOptions};
pub use crate::graphics3d::renderer3d::{extract_frustum_planes, read_camera_roll, read_frame_camera, read_matrix_determinant, read_view_rotation};
pub(crate) use crate::graphics3d::renderer3d::create_mesh_instance_vertex_array;
use crate::graphics3d::toon::toonlightresponse::{ToonBacklight, ToonLightColorUsage, ToonLightColorUsageAmount, ToonLightModel, ToonLightResponse, ToonRampTextureOptions, ToonShade, ToonSpecularRamp, TOON_MAXIMUM_BAND_STEPS, TOON_MAXIMUM_SPECULAR_RAMP_STEPS};
use crate::graphics3d::toon::toonlightset::{ToonLightSet, TOON_MAXIMUM_POINT_LIGHTS};
use crate::graphics3d::toon::toondrawqueue::ToonDrawQueue;
use crate::graphics3d::toon::toonuvmotion::{read_uv_motion, uv_motion_glsl_source, uv_motion_vertex_glsl_source};
use crate::graphics3d::toon::toondissolve::{dissolve_fragment_glsl_source, dissolve_sampler_glsl_source, dissolve_vertex_body_glsl_source, dissolve_vertex_head_glsl_source, is_dissolvable_material, ToonDissolve, DISSOLVE_UNIFORM_NAMES};
use crate::graphics3d::toon::toonmaterial::{ToonBlendMode, ToonDissolveMode, ToonHairTangentAxis, ToonMatcapBlend, ToonOutlineBaseColorMode, ToonShadeColorBlend, ToonSunDirectionBlend, ToonSunDirectionSpace, ToonVertexDetailChannel, ToonInstanceLayout, ToonMaterial, ToonMaterialChunks};

/// 한 모형이 쓰는 뼈대 수의 상한. (셰이더의 유니폼 배열 크기)
pub const TOON_MAXIMUM_JOINTS: usize = crate::graphics3d::jointblock::JOINT_BLOCK_MAXIMUM;

/// 한 모형이 쓰는 모프 타깃 수의 상한. (셰이더의 가중치 배열 크기, 엔진 SkinnedModel 과 같은 96, 넘는 타깃은 올리지 않는다)
pub const TOON_MAXIMUM_MORPH_TARGETS: usize = MORPH_TARGET_MAXIMUM;

/// 인스턴스 하나의 수 개수. (행렬 16, 틴트 4)
/// - 행렬은 아핀 3x4 로 읽는다. 아래 줄 네 칸(원소 3, 7, 11, 15)은 인스턴스 빛남(sRGB r, g, b 와 선형 세기)이다. (Godot MultiMesh, 유니티 BatchRendererGroup 의 3x4 행렬 꼴)
///   Matrix4 원소를 그대로 담으면 아래 줄이 0, 0, 0, 1 이라 빛남이 없다.
pub const TOON_INSTANCE_FLOAT_COUNT: usize = 20;

/// 텍스처 유닛. (점광 그림자 아틀라스 0, 램프, 매트캡, 해 그림자, 바탕색, 빛남, 데칼, 천사 고리, 머티리얼 텍스처는 8 부터 15 까지)
/// - 유닛 0 은 엔진 2D 가 기억하는 유닛이라 begin_frame 이 묶음을 적어 두고 end_frame 이 돌린다.
const LOCAL_SHADOW_TEXTURE_UNIT: u32 = 0;
const RAMP_TEXTURE_UNIT: u32 = 1;
const MATCAP_TEXTURE_UNIT: u32 = 2;
const SHADOW_TEXTURE_UNIT: u32 = 3;
const BASE_COLOR_TEXTURE_UNIT: u32 = 4;
const EMISSIVE_TEXTURE_UNIT: u32 = 5;
const DECAL_TEXTURE_UNIT: u32 = 6;
const ANGEL_RING_TEXTURE_UNIT: u32 = 7;
const FIRST_MATERIAL_TEXTURE_UNIT: u32 = 8;
/// 모서리 어둠(화면 공간 AO) 텍스처 유닛. (조각 셰이더 유닛 16 개를 머티리얼까지 다 쓰므로 그 뒤, WebGL2 가 보장하는 합친 유닛 32 안)
const AMBIENT_OCCLUSION_TEXTURE_UNIT: u32 = 16;
/// 노멀 맵 텍스처 유닛. (normal_texture 를 준 그리기만 묶는다. 안 쓰는 그리기는 기능 비트로 샘플러가 프로그램에서 빠진다)
const NORMAL_TEXTURE_UNIT: u32 = 17;
/// 마스크 텍스처 유닛. (mask_texture 를 준 그리기만 묶는다. 안 쓰는 그리기는 기능 비트로 샘플러가 프로그램에서 빠진다)
const MASK_TEXTURE_UNIT: u32 = 18;
/// 그늘 색 텍스처, 얼굴 그림자 맵, 컨트롤 텍스처 유닛. (준 그리기만 묶는다. 안 쓰는 그리기는 기능 비트로 샘플러가 프로그램에서 빠진다)
/// - 컨트롤 텍스처는 채널마다 다른 값을 묶은 한 장이다. (R 머리카락 하이라이트 이동, G 램프 줄 고르기, B 시차 높이, A 는 다음 기능의 자리, 유니티 HDRP Mask Map 처럼 채널을 묶는 꼴)
///   hair_shift_texture 는 컨트롤 텍스처의 R 과 hair_shift_scale 1 로 그린다. (같은 유닛, 같은 셈)
const SHADE_COLOR_TEXTURE_UNIT: u32 = 19;
const FACE_SHADOW_TEXTURE_UNIT: u32 = 20;
const CONTROL_TEXTURE_UNIT: u32 = 21;
/// 매트캡 전용 노멀 맵 유닛. (matcap_normal_texture 를 매트캡 텍스처와 같이 준 그리기만 묶는다. 안 쓰는 그리기는 그 갈래를 넣지 않은 몸이라 샘플러가 없다, 22 는 모프 타깃)
const MATCAP_NORMAL_TEXTURE_UNIT: u32 = 23;
/// 해칭 텍스처 유닛. (hatching_texture 를 준 그리기만 묶는다. 안 쓰는 그리기는 그 갈래를 넣지 않은 몸이라 샘플러가 없다, 22 는 모프 타깃)
const HATCHING_TEXTURE_UNIT: u32 = 24;
/// 몸이 그리기마다 묶는 내장 텍스처의 가장 큰 수. (재질 텍스처와 모프와 바깥선의 것은 따로 묶는다)
const BODY_TEXTURE_UNIT_COUNT: usize = 16;
/// 바깥선 굵기 텍스처(정점 셰이더)와 바깥선 색 텍스처(조각 셰이더) 유닛. (원본과 같은 자리, 준 그리기만 묶는다. 안 쓰는 그리기는 그 바깥선 갈래를 넣지 않은 바깥선이라 샘플러가 없다, 25, 26 은 환경 반사와 반사 프로브)
const OUTLINE_WIDTH_TEXTURE_UNIT: u32 = 27;
const OUTLINE_COLOR_TEXTURE_UNIT: u32 = 28;
/// 머리카락 깊이 판 유닛과 샘플러 이름. (화면 공간 앞머리 그림자 프로그램만 읽는다, 바깥선 굵기와 라이트맵은 제 그리기 앞에 다시 묶는다)
const HAIR_DEPTH_TEXTURE_UNIT: u32 = 27;
const HAIR_DEPTH_SAMPLER_NAME: &str = "hairDepthTexture";
/// 텍스처 좌표 움직임의 마스크 유닛. (ToonMaterial 이 움직임을 든 그리기만 묶는다. 안 쓰는 그리기는 그 갈래를 넣지 않은 프로그램이라 샘플러가 없다)
const UV_MOTION_MASK_TEXTURE_UNIT: u32 = 29;
/// 꼭짓점 색 어트리뷰트 자리. (원본 TOON_ATTRIBUTE_LOCATIONS.vertexColor, 껍데기 꼭짓점 색이 없는 모형의 바탕색 섞기에 흰 기본값을 건다)
const OUTLINE_VERTEX_COLOR_LOCATION: u32 = 2;
/// 셰이더를 든 재질(LitMaterial, UnlitMaterial)의 텍스처 유닛. (셰이더의 샘플러 목록 차례로 준다, 바탕색은 알파 시험 그림자 깊이와 같은 유닛, 툰 그리기는 자기 텍스처를 다시 묶어 겹쳐도 된다)
const MESH_TEXTURE_UNIT_LIST: [u32; 13] = [BASE_COLOR_TEXTURE_UNIT, EMISSIVE_TEXTURE_UNIT, DECAL_TEXTURE_UNIT, ANGEL_RING_TEXTURE_UNIT, NORMAL_TEXTURE_UNIT, MASK_TEXTURE_UNIT, SHADE_COLOR_TEXTURE_UNIT, FACE_SHADOW_TEXTURE_UNIT, CONTROL_TEXTURE_UNIT, MATCAP_NORMAL_TEXTURE_UNIT, HATCHING_TEXTURE_UNIT, RAMP_TEXTURE_UNIT, MATCAP_TEXTURE_UNIT];
/// 셰이더를 든 재질의 재질 블록 이름. (meshshaders.rs, 바인딩은 MATERIAL_BLOCK_BINDING)
const MESH_MATERIAL_BLOCK_NAME: &str = "MeshDrawMaterial";
/// 모프 가중치를 쓰지 않는 것으로 보는 크기. (셰이더 applyMorphTargets 가 건너뛰는 값과 같다)
const MORPH_WEIGHT_EPSILON: f64 = 0.0001;
/// 해칭 분포 곡선의 R, G, B, A 자리 기본값. (원본 HATCHING_LEVELS, 언리얼 툰 프로필의 분포 곡선)
const HATCHING_LEVELS: [f64; 4] = [0.75, 0.5, 0.25, 0.0];

/// 머티리얼이 그리기마다 묶을 수 있는 텍스처 수의 상한. (유닛 8 ~ 15)
pub const TOON_MAXIMUM_MATERIAL_TEXTURES: usize = 8;

/// 어트리뷰트 자리. (옛 이름, Renderer3D 의 ATTRIBUTE_LOCATIONS_3D 와 같은 값)
pub const TOON_ATTRIBUTE_LOCATIONS: [(&str, u32); 13] = ATTRIBUTE_LOCATIONS_3D;

const MATERIAL_BLOCK_NAME: &str = "ToonDrawMaterial"; // 재질 블록. (몸 프로그램의 재질 값 열아홉을 std140 으로, 유니티 SRP Batcher 의 UnityPerMaterial 꼴)
const OUTLINE_BLOCK_NAME: &str = "ToonDrawOutline"; // 바깥선 껍데기의 값 여섯. (vec4, vec3 + float, float 셋 = 12, 바깥선 갈래 프로그램은 그 뒤 vec4 셋 outlineSettings, outlineUvTransform, outlineBaseTint 를 더 읽는다, 11 자리는 std140 채움, TOON_OUTLINE_BLOCK_FIELDS_GLSL)
const OUTLINE_BLOCK_BINDING: u32 = 1;
const OUTLINE_BLOCK_FLOAT_COUNT: usize = 24; // 기본 바깥선이 읽는 앞 12 와 바깥선 갈래가 읽는 vec4 셋. (원본과 같다, 기본 바깥선의 블록 선언은 12 그대로, 큰 버퍼를 묶어도 된다)
/// 그리기 갈래마다 재질 블록에서 갈래를 켜는 float 자리. (원본 TOON_MATERIAL_BLOCK_FEATURE_INDICES, TOON_DRAW_FEATURE_LIST 차례, 셰이더의 TOON_USES_* 가 읽는 값, 품질 덜기가 지운 갈래는 0 으로 둔다)
/// - 재질 블록의 칸 수는 Renderer3D 의 MATERIAL_BLOCK_ROW_COUNT 다. (블록을 늘릴 때는 그 값과 write_material_block_values 를 같이 고친다)
///   새 몸 기능은 그 값을 읽는 셈과 같은 걸음에서 칸을 더한다. (읽지 않는 칸을 미리 두면 블록마다 올리고 견주는 값만 는다, 기능 갈래를 켜는 값은 이 표에도 적는다)
///   hairHighlightSettings.z (74) 는 머리카락 하이라이트 이동 배다. (0 이면 끔, hair_shift_texture 는 1)
///   normalSettings.w (47) 는 그늘 경계 옮김 세기(shade_grade_strength), hairHighlightSettings.w (75) 는 밝기 천장(maximum_brightness)이다. (0 이면 끔, 더하는 갈래만 읽는다)
///   블록 선언은 모든 몸 프로그램의 글이라 칸을 더하면 끈 그리기의 프로그램 글도 바뀐다. 더하는 갈래는 비어 있던 이 두 칸을 써 블록 선언과 크기가 그대로다.
///   빈 칸이 다 차서 vertexShade 와 sunOverride 는 블록이 아니라 켠 몸에만 선언하는 기본 블록 유니폼(vertexShadeSettings vec4, sunDirectionOverride vec3)을 그리기마다 올린다. (끈 몸의 글이 그대로다)
const TOON_MATERIAL_BLOCK_FEATURE_INDICES: [&[usize]; 28] = [&[24], &[25], &[26], &[28], &[20], &[42], &[44], &[46], &[48], &[50], &[59], &[63, 67], &[74], &[], &[47], &[75], &[], &[], &[], &[], &[], &[], &[], &[], &[], &[], &[], &[]];
/// 묶음 자리마다 버텍스 어레이를 지어 둘 모형 수. (넘으면 그 자리의 것을 모두 지우고 다시)
const BATCH_SLOT_MESH_LIMIT: usize = 8;
/// draw_with_count 가 그릴 것. (바깥선 껍데기, 몸, 둘 다)
pub(crate) const DRAW_PART_OUTLINE: u32 = 1;
pub(crate) const DRAW_PART_BODY: u32 = 2;
pub(crate) const DRAW_PART_ALL: u32 = 3;
/// 가짜 그림자. (draw_mesh_fake_shadow)
const DRAW_PART_FAKE_SHADOW: u32 = 4;
/// 가짜 그림자가 곱하는 색, 미는 거리, 더할 방향의 기본값. (원본 FAKE_SHADOW_COLOR, FAKE_SHADOW_OFFSET, FAKE_SHADOW_DIRECTION, 유한하지 않은 값을 받아도 이것으로 그린다)
const FAKE_SHADOW_COLOR: [f64; 3] = [0.8, 0.7, 0.75];
const FAKE_SHADOW_OFFSET: f64 = 0.02;
const FAKE_SHADOW_DIRECTION: [f64; 3] = [0.0; 3];
/// 메시 길의 앞머리 그림자를 그릴 때의 스텐실. (원본 HAIR_SHADOW_CAST_STENCIL, 적힌 화소에만 곱하고 그 비트를 지워 겹쳐도 한 번만)
const HAIR_SHADOW_CAST_STENCIL: StencilState = StencilState { reference: HAIR_SHADOW_STENCIL_BIT, compare: CompareFunction::Equal, pass_operation: StencilOperation::Zero, fail_operation: StencilOperation::Keep, depth_fail_operation: StencilOperation::Keep, read_mask: HAIR_SHADOW_STENCIL_BIT, write_mask: HAIR_SHADOW_STENCIL_BIT };
/// 받는 것을 다시 그릴 때 깊이를 당기는 값. (기울기 배와 깊이 판의 칸 수, 몸과 셰이더가 달라 생기는 끝자리 차이만 넘는다)
const HAIR_SHADOW_POLYGON_OFFSET_FACTOR: f32 = -0.1;
const HAIR_SHADOW_POLYGON_OFFSET_UNITS: f32 = -8.0;
const FRAME_BLOCK_NAME: &str = "ToonFrame"; // 프레임 블록. (FRAME_BLOCK_CHUNK)

//==============================================================================
/// 기억한 유니폼 하나. (원본 readUniformSlot 의 칸, serial 이 렌더러의 판 번호와 같을 때만 values 가 GL 의 값과 같다)
//==============================================================================
struct ToonUniformSlot {
	location: Option<GlUniformLocation>,
	serial: u64,
	values: Vec<f64>,
}

//==============================================================================
/// 같은 수인지. (원본 isSameNumber, 0 과 -0 을 가르고 NaN 은 늘 다르다)
//==============================================================================
fn is_same_number(left: f64, right: f64) -> bool {
	left == right && left.is_sign_negative() == right.is_sign_negative()
}

//==============================================================================
/// 그리기의 프로그램 종류. (on_before_draw 의 셋째 인자)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToonProgramKind {
	/// 몸.
	Solid,
	/// 바깥선 껍데기.
	Outline,
	/// 그림자 깊이.
	Depth,
	/// 가짜 그림자. (ToonDrawOptions 의 is_fake_shadow, draw_mesh_fake_shadow, 메시 길의 앞머리 그림자도)
	FakeShadow,
	/// 화면 공간 앞머리 그림자. (DrawQueue3D::set_hair_shadow)
	HairShadow,
}

//==============================================================================
/// 앞머리 그림자를 그리는 걸음. (원본 HAIR_SHADOW_DRAW_COVER, MARK, CAST, begin_hair_shadow_draws)
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HairShadowDrawKind {
	/// 화면 공간 길: 받는 것을 덮어 그린다. (머리카락 깊이 판을 읽는다)
	Cover,
	/// 메시 길: 받는 것의 보이는 화소에 스텐실의 맨 위 비트를 적는다. (색은 쓰지 않는다)
	Mark,
	/// 메시 길: 머리카락을 밀어 적힌 화소에만 색을 곱하고 그 비트를 지운다. (겹쳐도 한 번만)
	Cast,
}

//==============================================================================
/// 앞머리 그림자의 한 걸음. (원본 beginHairShadowDraws 의 인자)
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub(crate) struct HairShadowDraw {
	pub(crate) kind: HairShadowDrawKind,
	/// 곱할 색. ([r, g, b] sRGB, 세기를 섞은 것)
	pub(crate) color: [f64; 3],
	/// 그리는 영역. ([왼쪽, 아래, 1 / 너비, 1 / 높이] 픽셀)
	pub(crate) rect: [f64; 4],
	/// 미는 거리. ([오른쪽, 위쪽] 픽셀)
	pub(crate) offset: [f64; 2],
	/// 탭이 퍼지는 거리. (픽셀)
	pub(crate) softness: f64,
	/// 메시 길에서 클립 자리를 옮길 몫. ([오른쪽, 위쪽], 뷰포트가 2)
	pub(crate) clip_shift: [f64; 2],
}

/// 프레임 블록. (프로그램마다 올리던 프레임 값을 std140 블록 하나로, 패스마다 한 번 올리고 바인딩 2 에 묶는다, 차례와 자리는 write_frame_block_values)
/// - 몸, 바깥선, 깊이 프로그램의 정점과 조각 셰이더가 모두 같은 선언을 쓴다. (float 배열은 std140 에서 칸마다 vec4 자리)
macro_rules! frame_block_chunk {
	() => {
		"layout(std140) uniform ToonFrame {
	mat4 viewProjectionMatrix;
	mat4 lightViewProjectionMatrix;
	vec4 cameraPosition;
	vec3 cameraForward;
	float hdrOutput;
	mat3 viewRotation;
	vec3 outlineDistanceScale;
	float shadowEnabled;
	vec2 cameraRoll;
	vec2 outlineFadeDistance;
	float shadowStrength;
	float shadowTexelSize;
	vec2 ambientOcclusionOrigin;
	vec4 localShadowAtlas;
	vec4 localShadowPositions[4];
	vec4 localShadowForwards[4];
	vec4 localShadowUps[4];
	float localShadowTiles[4];
	float pointLightShadowSlots[8];
	vec4 shadowBias;
	float ambientOcclusionDirectLightingStrength;
	float frameTime;
	vec4 shadowFilterSettings;
};
"
	};
}
pub(crate) const FRAME_BLOCK_CHUNK: &str = frame_block_chunk!();

/// 세 정점 셰이더의 머리. (몸에만 있는 어트리뷰트도 모두 적는다, 바깥선 버텍스 어레이에 없는 것은 기본값으로 읽힘)
pub(crate) const VERTEX_HEAD_CHUNK: &str = "#version 300 es
in vec3 vertexPosition;
in vec3 vertexNormal;
in vec3 vertexColor;
in vec2 vertexMaterial;
in vec4 vertexDetail;
in vec4 vertexUv;
";

/// 꼭짓점을 본으로 움직이고 인스턴스 행렬을 고르는 셰이더 조각.
/// - instanced: 0 이면 인스턴스 아님, 1 이면 인스턴스 행렬과 틴트, 2 면 인스턴스 틴트만(모형 행렬은 유니폼).
/// - 인스턴스 행렬은 아핀 3x4 로 짓고, 네 열의 w(행렬의 아래 줄)는 인스턴스 빛남으로 읽는다. (TOON_INSTANCE_FLOAT_COUNT 머리말)
pub(crate) const VERTEX_COMMON_CHUNK: &str = concat!("in vec4 vertexJoints;
in vec4 vertexWeights;
in vec4 instanceMatrix0;
in vec4 instanceMatrix1;
in vec4 instanceMatrix2;
in vec4 instanceMatrix3;
in vec4 instanceTint;
", joint_block_glsl_source!(), "
uniform float skinned;
uniform float instanced;
uniform mat4 modelMatrix;
uniform vec3 instanceOrigin;
mat4 readSkinMatrix() {
	if (skinned < 0.5) {
		return mat4(1.0);
	}
	return jointMatrices[int(vertexJoints.x)] * vertexWeights.x + jointMatrices[int(vertexJoints.y)] * vertexWeights.y + jointMatrices[int(vertexJoints.z)] * vertexWeights.z + jointMatrices[int(vertexJoints.w)] * vertexWeights.w;
}
mat4 readModelMatrix() {
	if (instanced < 0.5 || instanced > 1.5) {
		return modelMatrix;
	}
	return mat4(vec4(instanceMatrix0.xyz, 0.0), vec4(instanceMatrix1.xyz, 0.0), vec4(instanceMatrix2.xyz, 0.0), vec4(instanceMatrix3.xyz + instanceOrigin, 1.0));
}
vec4 readInstanceTint() {
	if (instanced < 0.5) {
		return vec4(1.0);
	}
	return instanceTint;
}
vec4 readInstanceEmissive() {
	if (instanced < 0.5 || instanced > 1.5) {
		return vec4(0.0);
	}
	return vec4(instanceMatrix0.w, instanceMatrix1.w, instanceMatrix2.w, instanceMatrix3.w);
}
");

/// 모프 타깃 GLSL. (원본 TOON_MORPH_GLSL, 세 정점 셰이더와 화면 공간 바깥선의 선의 판에 넣는다, 엔진 MORPH_GLSL 과 같은 이름, 텍스처 꼴, 셈)
/// - 텍스처는 SkinnedModel::build_morph_texel_data 의 꼴이다. (텍셀 자리 = 모프 꼭짓점 번호, 타깃 블록 = [위치 행들][노멀 행들] 차례, RGBA32F)
/// - 모형의 꼭짓점 가운데 모프 델타가 있는 범위(morphFirstVertex 부터 morphVertexCount 개)만 텍스처에 담는다. 범위 밖 꼭짓점은 그대로다. (얼굴만 표정이 있는 캐릭터의 몸, 머리카락 꼭짓점이 텍스처를 차지하지 않는다)
/// - 정점 셰이더의 샘플러 기본 정밀도는 lowp 라(GLSL ES 3.00 4.5.4) highp 로 적는다. (델타를 실수 그대로 읽게)
/// - TOON_MORPH 를 정의하므로 머티리얼 정점 조각이 #ifdef TOON_MORPH 로 가를 수 있다.
/// - 원본 템플릿의 ${MORPH_WEIGHT_VECTOR_COUNT} 는 숫자 24 로 옮겼다. (시험이 상수와 같은지 본다)
macro_rules! toon_morph_glsl_source {
	() => {
		"#define TOON_MORPH
uniform highp sampler2D morphTexture;
uniform int morphTargetCount;
uniform int morphRowsPerTarget;
uniform int morphTextureWidth;
uniform int morphFirstVertex;
uniform int morphVertexCount;
uniform vec4 morphWeights[24];
vec3 fetchMorphDelta(int blockRow, int vertexIndex) {
	int texelX = vertexIndex % morphTextureWidth;
	int texelY = blockRow + vertexIndex / morphTextureWidth;
	return texelFetch(morphTexture, ivec2(texelX, texelY), 0).xyz;
}
void applyMorphTargets(inout vec3 position, inout vec3 normal) {
	int vertexIndex = gl_VertexID - morphFirstVertex;
	if (vertexIndex < 0 || vertexIndex >= morphVertexCount) {
		return;
	}
	for (int targetIndex = 0; targetIndex < morphTargetCount; ++targetIndex) {
		float weight = morphWeights[targetIndex >> 2][targetIndex & 3];
		if (abs(weight) < 0.0001) {
			continue;
		}
		int blockRow = targetIndex * 2 * morphRowsPerTarget;
		position += weight * fetchMorphDelta(blockRow, vertexIndex);
		normal += weight * fetchMorphDelta(blockRow + morphRowsPerTarget, vertexIndex);
	}
}
"
	};
}
pub(crate) use toon_morph_glsl_source;

/// 모프 타깃 GLSL. (toon_morph_glsl_source 의 글, 머티리얼 정점 조각이 #ifdef TOON_MORPH 로 가를 수 있다)
pub const TOON_MORPH_GLSL: &str = toon_morph_glsl_source!();

/// 정점 조각이 고칠 꼭짓점의 셰이더 조각. (월드로 옮기기 전, 원본 readVertexStructChunk 의 두 판)
/// - 모프 판은 꼭짓점을 읽자마자 모프 타깃을 건다. (머티리얼 정점 조각과 뼈대보다 먼저, glTF 와 엔진 SkinnedModel 처럼 모프 뒤 스키닝)
///   몸, 바깥선 껍데기, 그림자 깊이 셰이더가 모두 이 readVertex 를 쓰니 한 자리에서 셋에 같이 걸린다. 껍데기의 localNormal 은 미는 쪽이다.
/// - 모프가 없는 판은 모프를 넣기 전과 글이 바이트까지 같다.
macro_rules! vertex_struct_chunk {
	($morph_line:literal) => {
		concat!("struct ToonVertex {
	vec3 localPosition;
	vec3 localNormal;
	vec3 color;
	vec2 material;
	vec4 detail;
	vec2 uv;
	vec2 uv1;
	vec4 tint;
	vec4 emissive;
	mat4 modelMatrix;
};
ToonVertex readVertex() {
	ToonVertex vertex;
	vertex.localPosition = vertexPosition;
	vertex.localNormal = vertexNormal;
", $morph_line, "	vertex.color = vertexColor;
	vertex.material = vertexMaterial;
	vertex.detail = vertexDetail;
	vertex.uv = vertexUv.xy;
	vertex.uv1 = vertexUv.zw;
	vertex.tint = readInstanceTint();
	vertex.emissive = readInstanceEmissive();
	vertex.modelMatrix = readModelMatrix();
	return vertex;
}
")
	};
}
pub(crate) const VERTEX_STRUCT_CHUNK: &str = vertex_struct_chunk!("");
/// 모프 타깃을 거는 판. (TOON_MORPH_GLSL 뒤에 둔다)
pub(crate) const MORPH_VERTEX_STRUCT_CHUNK: &str = vertex_struct_chunk!("	applyMorphTargets(vertex.localPosition, vertex.localNormal);
");

/// 인스턴스 행렬 조각을 넣는 자리. (insert_instance_matrix, 위 조각의 글)
pub(crate) const INSTANCE_MATRIX_HEAD_ANCHOR: &str = "struct ToonVertex {";
/// 인스턴스 행렬 조각이 바꿀 셈. (위 조각의 글)
pub(crate) const INSTANCE_MATRIX_TEXT: &str = "readModelMatrix()";
/// 인스턴스 행렬 조각이 읽는 모형 안 자리. (위 조각의 글)
pub(crate) const INSTANCE_MATRIX_POSITION: &str = "vertex.localPosition";

/// 머티리얼에 조각이 없을 때의 빈 함수.
pub(crate) const DEFAULT_VERTEX_CHUNK: &str = "void applyVertex(inout ToonVertex vertex) {
}
";

const DEFAULT_SURFACE_CHUNK: &str = "void applySurface(inout ToonSurface surface) {
}
";

const DEFAULT_LIGHT_CHUNK: &str = "void applyLight(ToonSurface surface, inout ToonLighting lighting) {
}
";

/// 몸을 그리는 정점 셰이더의 몸통.
pub(crate) const SOLID_VERTEX_BODY: &str = "out vec3 worldPosition;
out vec3 localPosition;
out vec3 worldNormal;
out vec3 surfaceColor;
out vec2 surfaceMaterial;
out vec4 surfaceDetail;
out vec2 surfaceUv;
out vec2 surfaceUv1;
out vec4 surfaceTint;
out vec4 surfaceEmissive;
out vec4 lightSpacePosition;
void main() {
	ToonVertex vertex = readVertex();
	applyVertex(vertex);
	mat4 skinMatrix = readSkinMatrix();
	mat4 objectMatrix = vertex.modelMatrix;
	vec4 position = objectMatrix * skinMatrix * vec4(vertex.localPosition, 1.0);
	worldPosition = position.xyz;
	localPosition = vertex.localPosition;
	worldNormal = normalize(transpose(inverse(mat3(objectMatrix) * mat3(skinMatrix))) * vertex.localNormal);
	surfaceColor = vertex.color;
	surfaceMaterial = vertex.material;
	surfaceDetail = vertex.detail;
	surfaceUv = vertex.uv;
	surfaceUv1 = vertex.uv1;
	surfaceTint = vertex.tint;
	surfaceEmissive = vertex.emissive;
	// 해 그림자 치우침. (노멀 쪽으로 밀어 읽고, 깊이와 기울기 비례 몫만큼 빛 쪽으로 당겨 견준다, shadowBias 는 x 깊이, y 노멀 월드 거리, z 기울기 깊이, w 기울기 상한)
	vec3 shadowLightDirection = normalize(vec3(lightViewProjectionMatrix[0][2], lightViewProjectionMatrix[1][2], lightViewProjectionMatrix[2][2]));
	float shadowCosine = clamp(abs(dot(worldNormal, shadowLightDirection)), 0.0001, 1.0);
	float shadowSlope = min(sqrt(1.0 - shadowCosine * shadowCosine) / shadowCosine, shadowBias.w);
	lightSpacePosition = lightViewProjectionMatrix * vec4(position.xyz + worldNormal * shadowBias.y, 1.0);
	lightSpacePosition.z -= 2.0 * (shadowBias.x + shadowBias.z * shadowSlope) * lightSpacePosition.w;
	gl_Position = viewProjectionMatrix * position;
}
";

/// 몸 조각 셰이더의 기능 갈래. (원본 SOLID_FEATURE_CHUNK, 정의가 없으면 예전과 같은 유니폼 갈래이고, TOON_NO_* 를 정의하면 그 갈래의 글이 프로그램에서 빠진다)
/// - 쓰지 않는 갈래의 글은 건너뛰어도 프로그램 크기와 레지스터 몫을 차지해 화소마다 비용이 든다.
macro_rules! solid_feature_chunk {
	() => {
		"#ifdef TOON_NO_BASE_TEXTURE
#define TOON_USES_BASE_TEXTURE false
#else
#define TOON_USES_BASE_TEXTURE (textureEnabled.x > 0.5)
#endif
#ifdef TOON_NO_EMISSIVE_TEXTURE
#define TOON_USES_EMISSIVE_TEXTURE false
#else
#define TOON_USES_EMISSIVE_TEXTURE (textureEnabled.y > 0.5)
#endif
#ifdef TOON_NO_DECAL_TEXTURE
#define TOON_USES_DECAL_TEXTURE false
#else
#define TOON_USES_DECAL_TEXTURE (textureEnabled.z > 0.5)
#endif
#ifdef TOON_NO_MATCAP
#define TOON_USES_MATCAP false
#else
#define TOON_USES_MATCAP (matcapSettings.x > 0.5)
#endif
#ifdef TOON_NO_ANGEL_RING
#define TOON_USES_ANGEL_RING false
#else
#define TOON_USES_ANGEL_RING (angelRingSettings.x > 0.5)
#endif
#ifdef TOON_NO_RAMP_TEXTURE
#define TOON_USES_RAMP_TEXTURE false
#else
#define TOON_USES_RAMP_TEXTURE (rampTextureEnabled > 0.5)
#endif
#ifdef TOON_NO_SHADE_STOPS
#define TOON_USES_SHADE_STOPS false
#else
#define TOON_USES_SHADE_STOPS (shadeStopCount >= 2)
#endif
#ifdef TOON_NO_SHADOW
#define TOON_USES_SHADOW false
#else
#define TOON_USES_SHADOW (receivesShadow > 0.5)
#endif
#ifdef TOON_NO_INTENSITY_LIMIT
#define TOON_USES_INTENSITY_LIMIT false
#else
#define TOON_USES_INTENSITY_LIMIT (lightIntensityLimit > 0.5)
#endif
#ifdef TOON_NO_RIM
#define TOON_USES_RIM false
#else
#define TOON_USES_RIM (rimLight.a > 0.0)
#endif
#ifdef TOON_NO_SHADE_RIM
#define TOON_USES_SHADE_RIM false
#else
#define TOON_USES_SHADE_RIM (shadeRimLight.a > 0.0)
#endif
#ifdef TOON_NO_NORMAL_MAP
#define TOON_USES_NORMAL_MAP false
#else
#define TOON_USES_NORMAL_MAP (normalSettings.x > 0.5)
#endif
#ifdef TOON_NO_BOX_PROJECTION
#define TOON_USES_BOX_PROJECTION false
#else
#define TOON_USES_BOX_PROJECTION (normalSettings.z > 0.0)
#endif
#ifdef TOON_NO_MASK_TEXTURE
#define TOON_USES_MASK_TEXTURE false
#else
#define TOON_USES_MASK_TEXTURE (surfaceSettings.x > 0.5)
#endif
#ifdef TOON_NO_SHADE_COLOR_TEXTURE
#define TOON_USES_SHADE_COLOR_TEXTURE false
#else
#define TOON_USES_SHADE_COLOR_TEXTURE (surfaceSettings.z > 0.5)
#endif
#ifdef TOON_NO_FACE_SHADOW_TEXTURE
#define TOON_USES_FACE_SHADOW_TEXTURE false
#else
#define TOON_USES_FACE_SHADOW_TEXTURE (faceRightSettings.w > 0.5)
#endif
#ifdef TOON_NO_HAIR_HIGHLIGHT
#define TOON_USES_HAIR_HIGHLIGHT false
#else
#define TOON_USES_HAIR_HIGHLIGHT (hairHighlightColor.w > 0.0 || hairHighlightSecondaryColor.w > 0.0)
#endif
#ifdef TOON_NO_HAIR_SHIFT_TEXTURE
#define TOON_USES_HAIR_SHIFT_TEXTURE false
#else
#define TOON_USES_HAIR_SHIFT_TEXTURE (hairHighlightSettings.z != 0.0)
#endif
#ifdef TOON_NO_POINT_SPOT
#define TOON_USES_POINT_SPOT false
#else
#define TOON_USES_POINT_SPOT (spot.w > 0.5)
#endif
#ifdef TOON_NO_POINT_DECAY
#define TOON_USES_POINT_DECAY false
#else
#define TOON_USES_POINT_DECAY (shape.x > 0.0)
#endif
#ifdef TOON_NO_POINT_RANGE
#define TOON_USES_POINT_RANGE false
#else
#define TOON_USES_POINT_RANGE (lightRange > 0.0)
#endif
#ifdef TOON_NO_SPECULAR
#define TOON_USES_SPECULAR false
#else
#define TOON_USES_SPECULAR (specularLight.x > 0.0)
#endif
#ifdef TOON_NO_SOFT_SHADOW
#define TOON_USES_SOFT_SHADOW false
#else
#define TOON_USES_SOFT_SHADOW (shadowFilterSettings.x > 0.5)
#endif
"
	};
}

/// 몸 조각 셰이더의 기능 갈래 이름. (원본 TOON_FEATURE_DEFINE_LIST, 갈래가 켜져 있으면 그 갈래를 쓰는 그리기, 꺼져 있으면 TOON_NO_* 를 정의해 글을 뺀다)
/// - 렌더러가 그리기의 텍스처, 빛 묶음, 그림자 입력을 보고 스스로 비트를 정한다. (유니티 셰이더 키워드 변형과 같은 꼴, 게임이 이름을 적지 않는다)
/// - 이 목록은 지운 갈래의 #define 을 소스에 넣는 차례다. (차례가 소스 글이라 새 이름은 뒤에 붙인다)
/// - 비트는 두 낱말에 둔다. 그리기 낱말(그리기 꼴이 켜는 것, TOON_DRAW_FEATURE_LIST)과 빛 낱말(빛 묶음이 켜는 것, TOON_LIGHT_FEATURE_LIST, 자리 i 가 비트 i).
///   그리기 낱말은 프로그램 칸 비트 둘(LOD 교차 페이드 비트 14, 모프 비트 30)을 같이 든다. 그리기 갈래는 그 둘을 건너뛰고 차례로 비트를 받는다. (툰 셰이더의 reserved_material_keyword_mask)
///   그래서 지금 갈래 14 개는 비트 0 ~ 13 그대로이고, 새 갈래는 TOON_DRAW_FEATURE_LIST 끝에 붙이면 비트 15 부터 받는다. 그리기 낱말은 갈래 29 개, 빛 낱말은 22 개까지 든다. (넘으면 셰이더를 지을 때 패닉한다)
///   원본은 갈래가 32 를 넘어 자바스크립트 비트 연산(32 비트 정수) 하나에 담기지 않아 나눴고, 러스트도 같은 이름과 차례를 쓴다. 프로그램 열쇠도 두 낱말을 쓴다.
/// - alphaTest 는 버리기 문(discard)이다. alpha_cutoff 를 준 그리기만 켜고, 나머지 몸은 버리기 문이 없는 프로그램을 쓴다. (유니티 URP 의 _ALPHATEST_ON 셰이더 변형)
/// - pointLights 는 점광 고리 자체다. 빛 묶음이 셰이더에 넘기는 점광이 하나라도 있을 때만 켠다. (유니티 URP 의 _ADDITIONAL_LIGHTS 키워드)
/// - specular 는 빛 묶음의 하이라이트(반사광)다. 세기가 0 이면 끈다. (유니티 URP 의 _SPECULARHIGHLIGHTS_OFF 키워드, 머리카락 하이라이트는 따로)
/// - softShadow 는 해 그림자의 3x3 PCF 다. 품질 항목 ShadowFilter 가 Hard 면 끄고 비교 읽기 한 번(하드웨어 쌍선형 비교)만 남긴다. (유니티 URP 의 _SHADOWS_SOFT 키워드)
///   켠 몸(기본 몸 포함)은 프레임 블록의 shadowFilterSettings.x 로 다시 갈라, 변형을 짓는 동안 기본 몸으로 그려도 같은 화면이다.
/// - shadowCompare 는 해 그림자를 비교 샘플러(sampler2DShadow)로 읽는 갈래다. PCSS(Pcss16, Pcss32)면 끄고, 같은 유닛을 비교를 끈 샘플러 객체와 highp sampler2D 로 읽어 손으로 견준다.
///   (0.4.1 설계 C D1 의 날 깊이 읽기, 샘플러 수가 늘지 않는다) 기본 몸은 비교 갈래라, PCSS 변형을 짓는 동안은 3x3 PCF 로 그린다.
/// - 그림자 두 비트는 해 그림자를 받지 않는 그리기(그림자 갈래가 꺼진 것)와 받을 그림자가 없을 때 모두 켠다. (글을 바꾸지 않으니 열쇠를 하나로 모은다, read_shadow_feature_mask)
/// - 더하는 갈래(TOON_ADDED_FEATURE_LIST)는 거꾸로 켤 때만 글이 들어간다. 모든 갈래를 켠 기본 몸에는 없고 TOON_NO_ 정의도 내지 않으니(TOON_FEATURE_DEFINE_LIST 밖), 끈 그리기의 프로그램은 갈래를 더하기 전과 바이트까지 같다.
///   켠 그리기만 그 글을 넣은 몸 변형으로 그린다. (유니티 shader_feature 의 켤 때 컴파일되는 키워드와 같은 꼴, insert_added_features)
///   shadeGrade 는 그늘 경계 옮김 텍스처(마스크 텍스처의 A, shade_grade_strength), maximumBrightness 는 확산 몫의 밝기 천장이다.
///   vertexShade 는 꼭짓점 무늬 칸의 채널로 그늘 문턱과 해 확산 세기를 바꾸는 것(vertex_shade_offset_channel, vertex_diffuse_channel), sunOverride 는 해 방향 덮기(sun_direction_override)다.
///   rampRowControl 은 컨트롤 텍스처 G 로 램프 줄 고르기(ramp_row_from_control)다. 빛 낱말의 rampRows 가 켜진 몸에만 글이 들어간다.
///   빛 낱말에도 더하는 갈래가 있다. rampRows 는 여러 줄 램프 텍스처(ToonRampTextureOptions 의 row_count 가 2 이상이거나 반사 줄), specularRamp 는 반사 램프(set_specular_ramp 의 칸이나 램프 텍스처의 반사 줄)다.
///   rampRows 는 램프 텍스처 갈래(rampTexture)가 켜진 몸에만 글이 들어간다. (read_active_added_features)
///   rimShade 는 림 그늘(set_rim_shade, 가장자리를 그늘처럼 어둡게), backlight 는 역광(set_backlight, 해가 뒤에 있을 때 가장자리에 드는 빛)이다. (빛 낱말)
///   ambientOcclusionColor 는 모서리 어둠의 색(set_ambient_occlusion_color 의 색이나 다중 반사)이다. 모서리 어둠을 받는 몸에만 글이 들어간다. (빛 낱말, 렌더러에 건 값이 정하고 빛 묶음과 상관없다)
///   matcapTransform 은 매트캡 흐림, UV 배와 돌림, 기울임 고정, 마스크 반전(matcap_blur, matcap_uv_scale, matcap_uv_rotation, is_matcap_roll_stabilized, is_matcap_mask_inverted),
///   matcapNormalTexture 는 매트캡 전용 노멀 맵(matcap_normal_texture)이다. 두 갈래는 매트캡 갈래(matcap)가 켜진 몸에만 글이 들어간다. (그리기 낱말)
///   hatching 은 해칭 무늬(hatching_texture), parallax 는 시차(parallax_scale), emissionAnimation 은 빛남 애니메이션(emission_scroll, emission_rotation_speed, emission_color_shift_speed, emission_view_shift_amount)이다. (그리기 낱말, 기대는 갈래 없음)
///   dissolve 는 디졸브(dissolve_mode 와 0 보다 큰 dissolve_amount)다. 바깥선 껍데기, 그림자 깊이, 선의 판도 같은 갈래를 켠다. (그리기 낱말, toondissolve.rs)
///   characterShadow 는 캐릭터 칸이 있는 그림자 판(ShadowMap::set_character_shadow_enabled)을 받는 것이다. 칸마다의 자리로 옮겨 읽어야 하니 그런 판을 받는 몸은 모두 켜고, 캐릭터 칸까지 받을지(receives_character_shadow)는 유니폼이다.
///   shadowExtinction 은 그림자 꿰뚫음(0 보다 큰 shadow_extinction)이다. 비교를 끈 샘플러로 날 깊이를 읽는다. (둘 다 그리기 낱말, shadow 갈래에 기대고 받을 그림자가 없으면 끈다, read_feature_mask, shadowregion.rs)
///   surfaceCoverage 는 뒷면을 그리는 것(Back 이 아닌 cull_mode)과 바탕 텍스처의 알파를 읽지 않는 것(is_alpha_ignored)이다. (그리기 낱말)
///   uvMotion 은 텍스처 좌표의 돌림과 움직임 마스크(ToonMaterial::set_uv_motion 으로 준 그리기)다. 바깥선 껍데기, 알파 시험 그림자 깊이, 알파 시험 선의 판도 같은 갈래를 켠다. (그리기 낱말, toonuvmotion.rs)
///   rimLift 는 림 들기(0 이 아닌 set_rim_lift)다. 림 갈래(rim)가 켜진 몸에만 글이 들어간다. (빛 낱말)
const TOON_FEATURE_DEFINE_LIST: [&str; 26] = ["baseTexture", "emissiveTexture", "decalTexture", "matcap", "angelRing", "rampTexture", "shadeStops", "rim", "shadeRim", "shadow", "intensityLimit", "normalMap", "boxProjection", "maskTexture", "shadeColorTexture", "faceShadowTexture", "hairHighlight", "hairShiftTexture", "pointSpot", "pointDecay", "pointRange", "alphaTest", "pointLights", "specular", "softShadow", "shadowCompare"];
/// 기능 갈래 이름이 정의하는 이름. (원본 TOON_FEATURE_DEFINE_TABLE)
const TOON_FEATURE_DEFINE_TABLE: [(&str, &str); 26] = [("baseTexture", "TOON_NO_BASE_TEXTURE"), ("emissiveTexture", "TOON_NO_EMISSIVE_TEXTURE"), ("decalTexture", "TOON_NO_DECAL_TEXTURE"), ("matcap", "TOON_NO_MATCAP"), ("angelRing", "TOON_NO_ANGEL_RING"), ("rampTexture", "TOON_NO_RAMP_TEXTURE"), ("shadeStops", "TOON_NO_SHADE_STOPS"), ("rim", "TOON_NO_RIM"), ("shadeRim", "TOON_NO_SHADE_RIM"), ("shadow", "TOON_NO_SHADOW"), ("intensityLimit", "TOON_NO_INTENSITY_LIMIT"), ("normalMap", "TOON_NO_NORMAL_MAP"), ("boxProjection", "TOON_NO_BOX_PROJECTION"), ("maskTexture", "TOON_NO_MASK_TEXTURE"), ("shadeColorTexture", "TOON_NO_SHADE_COLOR_TEXTURE"), ("faceShadowTexture", "TOON_NO_FACE_SHADOW_TEXTURE"), ("hairHighlight", "TOON_NO_HAIR_HIGHLIGHT"), ("hairShiftTexture", "TOON_NO_HAIR_SHIFT_TEXTURE"), ("pointSpot", "TOON_NO_POINT_SPOT"), ("pointDecay", "TOON_NO_POINT_DECAY"), ("pointRange", "TOON_NO_POINT_RANGE"), ("alphaTest", "TOON_NO_ALPHA_TEST"), ("pointLights", "TOON_NO_POINT_LIGHTS"), ("specular", "TOON_NO_SPECULAR"), ("softShadow", "TOON_NO_SOFT_SHADOW"), ("shadowCompare", "TOON_NO_SHADOW_COMPARE")];
/// 그리기 꼴이 켜는 갈래 이름. (원본 TOON_DRAW_FEATURE_LIST, 자리 i 의 비트는 TOON_DRAW_FEATURE_BIT_LIST)
const TOON_DRAW_FEATURE_LIST: [&str; 29] = ["baseTexture", "emissiveTexture", "decalTexture", "matcap", "angelRing", "shadow", "normalMap", "boxProjection", "maskTexture", "shadeColorTexture", "faceShadowTexture", "hairHighlight", "hairShiftTexture", "alphaTest", "shadeGrade", "maximumBrightness", "vertexShade", "sunOverride", "rampRowControl", "matcapTransform", "matcapNormalTexture", "hatching", "parallax", "emissionAnimation", "dissolve", "characterShadow", "shadowExtinction", "surfaceCoverage", "uvMotion"];
/// 더하는 갈래. (원본 TOON_ADDED_FEATURE_LIST, 켤 때만 몸 글에 들어간다, 그리기 갈래는 TOON_DRAW_FEATURE_LIST 의 끝, 빛 갈래는 TOON_LIGHT_FEATURE_LIST 의 끝)
const TOON_ADDED_FEATURE_LIST: [&str; 25] = ["shadeGrade", "maximumBrightness", "vertexShade", "sunOverride", "rampRowControl", "matcapTransform", "matcapNormalTexture", "hatching", "parallax", "emissionAnimation", "dissolve", "characterShadow", "shadowExtinction", "surfaceCoverage", "uvMotion", "rampRows", "specularRamp", "rimShade", "backlight", "environmentDiffuse", "lightProbeDiffuse", "lightmapDiffuse", "lightmapDirection", "ambientOcclusionColor", "rimLift"];
/// 빛 묶음이 켜는 갈래 이름. (원본 TOON_LIGHT_FEATURE_LIST, 자리 i 가 빛 낱말의 비트 i, prewarm_draw_queue_with_options 의 light_feature_list 이름)
const TOON_LIGHT_FEATURE_LIST: [&str; 22] = ["rampTexture", "shadeStops", "rim", "shadeRim", "intensityLimit", "pointSpot", "pointDecay", "pointRange", "pointLights", "specular", "softShadow", "shadowCompare", "rampRows", "specularRamp", "rimShade", "backlight", "environmentDiffuse", "lightProbeDiffuse", "lightmapDiffuse", "lightmapDirection", "ambientOcclusionColor", "rimLift"];
const TOON_DRAW_FEATURE_BASE_TEXTURE: u32 = 1;
const TOON_DRAW_FEATURE_EMISSIVE_TEXTURE: u32 = 2;
const TOON_DRAW_FEATURE_DECAL_TEXTURE: u32 = 4;
const TOON_DRAW_FEATURE_MATCAP: u32 = 8;
const TOON_DRAW_FEATURE_ANGEL_RING: u32 = 16;
const TOON_DRAW_FEATURE_SHADOW: u32 = 32;
const TOON_DRAW_FEATURE_NORMAL_MAP: u32 = 64;
const TOON_DRAW_FEATURE_BOX_PROJECTION: u32 = 128;
const TOON_DRAW_FEATURE_MASK_TEXTURE: u32 = 256;
const TOON_DRAW_FEATURE_SHADE_COLOR_TEXTURE: u32 = 512;
const TOON_DRAW_FEATURE_FACE_SHADOW_TEXTURE: u32 = 1024;
const TOON_DRAW_FEATURE_HAIR_HIGHLIGHT: u32 = 2048;
const TOON_DRAW_FEATURE_HAIR_SHIFT_TEXTURE: u32 = 4096;
const TOON_DRAW_FEATURE_ALPHA_TEST: u32 = 8192;
/// 비트 15. (비트 14 는 LOD 교차 페이드 칸 비트라 건너뛴다)
const TOON_DRAW_FEATURE_SHADE_GRADE: u32 = 32768;
/// 비트 16.
const TOON_DRAW_FEATURE_MAXIMUM_BRIGHTNESS: u32 = 65536;
/// 비트 17.
const TOON_DRAW_FEATURE_VERTEX_SHADE: u32 = 131072;
/// 비트 18.
const TOON_DRAW_FEATURE_SUN_OVERRIDE: u32 = 262144;
/// 비트 19.
const TOON_DRAW_FEATURE_RAMP_ROW_CONTROL: u32 = 524288;
/// 비트 20.
const TOON_DRAW_FEATURE_MATCAP_TRANSFORM: u32 = 1048576;
/// 비트 21.
const TOON_DRAW_FEATURE_MATCAP_NORMAL_TEXTURE: u32 = 2097152;
/// 비트 22.
const TOON_DRAW_FEATURE_HATCHING: u32 = 4194304;
/// 비트 23.
const TOON_DRAW_FEATURE_PARALLAX: u32 = 8388608;
/// 비트 24.
const TOON_DRAW_FEATURE_EMISSION_ANIMATION: u32 = 16777216;
/// 비트 25. (몸만이 아니라 바깥선 껍데기, 그림자 깊이, 선의 판도 같은 갈래를 넣는다)
const TOON_DRAW_FEATURE_DISSOLVE: u32 = 33554432;
/// 비트 26. (그리기 꼴이 아니라 받는 그림자 판이 정한다, read_feature_mask)
const TOON_DRAW_FEATURE_CHARACTER_SHADOW: u32 = 67108864;
/// 비트 27.
const TOON_DRAW_FEATURE_SHADOW_EXTINCTION: u32 = 134217728;
/// 비트 28.
const TOON_DRAW_FEATURE_SURFACE_COVERAGE: u32 = 268435456;
/// 비트 29. (몸만이 아니라 바깥선 껍데기, 알파 시험 그림자 깊이, 알파 시험 선의 판도 같은 갈래를 넣는다)
const TOON_DRAW_FEATURE_UV_MOTION: u32 = 536870912;
/// 더하는 갈래 비트. (원본 TOON_DRAW_FEATURE_ADDED, 기본 몸에 없는 갈래)
const TOON_DRAW_FEATURE_ADDED: u32 = TOON_DRAW_FEATURE_SHADE_GRADE | TOON_DRAW_FEATURE_MAXIMUM_BRIGHTNESS | TOON_DRAW_FEATURE_VERTEX_SHADE | TOON_DRAW_FEATURE_SUN_OVERRIDE | TOON_DRAW_FEATURE_RAMP_ROW_CONTROL | TOON_DRAW_FEATURE_MATCAP_TRANSFORM | TOON_DRAW_FEATURE_MATCAP_NORMAL_TEXTURE | TOON_DRAW_FEATURE_HATCHING | TOON_DRAW_FEATURE_PARALLAX | TOON_DRAW_FEATURE_EMISSION_ANIMATION | TOON_DRAW_FEATURE_DISSOLVE | TOON_DRAW_FEATURE_CHARACTER_SHADOW | TOON_DRAW_FEATURE_SHADOW_EXTINCTION | TOON_DRAW_FEATURE_SURFACE_COVERAGE | TOON_DRAW_FEATURE_UV_MOTION;
/// 그리기 갈래 자리마다의 그리기 낱말 비트. (원본 TOON_DRAW_FEATURE_BIT_LIST, 프로그램 칸 비트 TOON_PROGRAM_SLOT_BITS 를 건너뛴 차례, 툰 셰이더의 read_material_keyword_bit 와 같다)
const TOON_DRAW_FEATURE_BIT_LIST: [u32; TOON_DRAW_FEATURE_LIST.len()] = read_toon_draw_feature_bit_list();
/// 기본 몸이 지닌 그리기 낱말의 모든 갈래. (원본 TOON_DRAW_FEATURE_ALL, 프로그램 칸 비트와 더하는 갈래는 빼고, 지금 16383)
const TOON_DRAW_FEATURE_ALL: u32 = read_toon_draw_feature_all() & !TOON_DRAW_FEATURE_ADDED;
/// 모프 타깃 비트. (그리기 낱말, 몸 조각 셰이더의 갈래가 아니라 세 정점 셰이더에 TOON_MORPH_GLSL 을 넣은 프로그램 칸을 고른다, 모형에 모프 타깃이 있고 쓰는 가중치가 있는 그리기만 켠다)
/// - 나머지 비트는 그 칸 안의 몸 기능 갈래를 고른다. 꺼진 그리기는 모프를 넣기 전과 같은 프로그램을 쓴다.
/// - 그리기 갈래 비트와 겹치지 않게 높은 자리에 둔다. (갈래가 늘어도 그대로, 원본처럼 32 비트 부호 칸은 쓰지 않는다)
const TOON_DRAW_FEATURE_MORPH: u32 = 1073741824;
/// LOD 교차 페이드 디더 비트. (그리기 낱말, 원본 TOON_DRAW_FEATURE_LOD_FADE, 몸 조각 셰이더의 갈래가 아니라 몸, 바깥선 껍데기, 그림자 깊이 조각 셰이더 넷에 TOON_LOD_FADE_GLSL 을 넣은 프로그램 칸을 고른다, 꼴의 lod_fade 가 1 보다 작은 그리기만 켠다)
/// - 모든 갈래 비트(TOON_DRAW_FEATURE_ALL) 밖에 둔다. 꺼진 그리기는 디더를 넣기 전과 바이트까지 같은 프로그램을 쓴다. (유니티 LOD_FADE_CROSSFADE 셰이더 변형)
const TOON_DRAW_FEATURE_LOD_FADE: u32 = 16384;
/// 프로그램 칸을 가르는 그리기 낱말 비트. (모프 타깃과 LOD 교차 페이드, 칸 열쇠의 셋째 자리, 원본 칸 열쇠의 /morph 와 /lodFade)
const TOON_PROGRAM_SLOT_BITS: u32 = TOON_DRAW_FEATURE_MORPH | TOON_DRAW_FEATURE_LOD_FADE;
/// 장면 빛의 색에 곱할 π. (f32, litshader.rs 의 LIT_PI 와 같은 수, 옛 겉모습의 꼴 없는 그리기가 받는 해의 빛)
#[allow(clippy::approx_constant)]
const LIGHT_COLOR_SCALE: f32 = 3.14159265;
/// 바깥선 갈래. (원본 TOON_OUTLINE_FEATURE_LIST, 켠 것만 바깥선 껍데기의 정점, 조각 셰이더에 넣는다, 끈 그리기는 글이 그대로인 기본 바깥선 프로그램, 비트는 바깥선 낱말 TOON_OUTLINE_FEATURE_BIT_LIST)
/// - 바깥선 프로그램은 Shader 요청의 재질 낱말 자리(material_keyword_mask)에 이 낱말을 받는다. (몸의 그리기 낱말과 따로, compose_toon_shader_sources)
const TOON_OUTLINE_FEATURE_LIST: [&str; 6] = ["outlineWidthTexture", "outlineColorTexture", "outlineBaseColor", "dissolve", "outlineVertexDepth", "uvMotion"];
const TOON_OUTLINE_FEATURE_WIDTH_TEXTURE: u32 = 1; // 굵기 텍스처. (정점 셰이더가 R 을 굵기 배에 곱한다)
const TOON_OUTLINE_FEATURE_COLOR_TEXTURE: u32 = 2; // 색 텍스처. (조각 셰이더가 rgb 를 선 색에 곱한다)
const TOON_OUTLINE_FEATURE_BASE_COLOR: u32 = 4; // 바탕색 섞기. (몸의 바탕색을 선 색에 곱하거나 섞는다)
const TOON_OUTLINE_FEATURE_DISSOLVE: u32 = 8; // 디졸브. (몸이 녹은 자리의 선을 버리거나 비치게, 몸의 디졸브 갈래와 같이 켠다)
const TOON_OUTLINE_FEATURE_VERTEX_DEPTH: u32 = 16; // 꼭짓점 깊이 밀기. (껍데기 점마다의 깊이 밀기 x outline_vertex_depth_scale 을 outlineOffsetZ 에 더한다)
const TOON_OUTLINE_FEATURE_UV_MOTION: u32 = 32; // 텍스처 좌표의 움직임. (굵기, 색, 바탕 텍스처를 읽는 바깥선만 켠다)
/// 바깥선 갈래마다 낱말 비트. (TOON_OUTLINE_FEATURE_LIST 차례, 원본 TOON_OUTLINE_FEATURE_BIT_TABLE)
const TOON_OUTLINE_FEATURE_BIT_LIST: [u32; 6] = [TOON_OUTLINE_FEATURE_WIDTH_TEXTURE, TOON_OUTLINE_FEATURE_COLOR_TEXTURE, TOON_OUTLINE_FEATURE_BASE_COLOR, TOON_OUTLINE_FEATURE_DISSOLVE, TOON_OUTLINE_FEATURE_VERTEX_DEPTH, TOON_OUTLINE_FEATURE_UV_MOTION];
/// 그림자 깊이 갈래. (원본 TOON_DEPTH_FEATURE_LIST, 켠 것만 그림자 깊이와 알파 시험 그림자 깊이의 정점, 조각 셰이더에 넣는다, 끈 그리기는 글이 그대로인 기본 깊이 프로그램)
/// - 그림자 깊이와 선의 판(DepthNormals) 패스는 그리기 낱말의 그 비트만 읽는다. (compose_toon_shader_sources)
/// - uvMotion 은 알파 시험 그림자 깊이에만 글이 들어간다.
const TOON_DEPTH_FEATURE_LIST: [&str; 2] = ["dissolve", "uvMotion"];
const DEPTH_VARIANT_ALPHA_TEST: u32 = 1; // 그림자 깊이 칸 번호의 알파 시험 비트. (ensure_depth_variant)
const DEPTH_VARIANT_DISSOLVE: u32 = 2; // 그림자 깊이 칸 번호의 디졸브 비트.
const DEPTH_VARIANT_UV_MOTION: u32 = 4; // 그림자 깊이 칸 번호의 텍스처 좌표 움직임 비트. (알파 시험과 같이 켠다)
pub(crate) const FAKE_SHADOW_VARIANT_HAIR: u32 = 8; // 가짜 그림자 칸 번호의 화면 공간 앞머리 그림자 비트. (그림자 깊이 칸에는 없다, read_fake_shadow_pass)
const TOON_LIGHT_FEATURE_RAMP_TEXTURE: u32 = 1;
const TOON_LIGHT_FEATURE_SHADE_STOPS: u32 = 2;
const TOON_LIGHT_FEATURE_RIM: u32 = 4;
const TOON_LIGHT_FEATURE_SHADE_RIM: u32 = 8;
const TOON_LIGHT_FEATURE_INTENSITY_LIMIT: u32 = 16;
const TOON_LIGHT_FEATURE_POINT_SPOT: u32 = 32;
const TOON_LIGHT_FEATURE_POINT_DECAY: u32 = 64;
const TOON_LIGHT_FEATURE_POINT_RANGE: u32 = 128;
const TOON_LIGHT_FEATURE_POINT_LIGHTS: u32 = 256;
const TOON_LIGHT_FEATURE_SPECULAR: u32 = 512;
const TOON_LIGHT_FEATURE_SOFT_SHADOW: u32 = 1024;
const TOON_LIGHT_FEATURE_SHADOW_COMPARE: u32 = 2048;
const TOON_LIGHT_FEATURE_RAMP_ROWS: u32 = 4096;
const TOON_LIGHT_FEATURE_SPECULAR_RAMP: u32 = 8192;
const TOON_LIGHT_FEATURE_RIM_SHADE: u32 = 16384;
const TOON_LIGHT_FEATURE_BACKLIGHT: u32 = 32768;
const TOON_LIGHT_FEATURE_ENVIRONMENT_DIFFUSE: u32 = 65536;
const TOON_LIGHT_FEATURE_LIGHT_PROBE_DIFFUSE: u32 = 131072;
const TOON_LIGHT_FEATURE_LIGHTMAP_DIFFUSE: u32 = 262144;
const TOON_LIGHT_FEATURE_LIGHTMAP_DIRECTION: u32 = 524288;
/// 비트 20. (빛 묶음이 아니라 렌더러에 건 모서리 어둠의 색이 정한다, read_light_feature_mask)
const TOON_LIGHT_FEATURE_AMBIENT_OCCLUSION_COLOR: u32 = 1048576;
/// 비트 21.
const TOON_LIGHT_FEATURE_RIM_LIFT: u32 = 2097152;
/// 빛 낱말의 더하는 갈래 비트. (원본 TOON_LIGHT_FEATURE_ADDED, 기본 몸에 없는 갈래)
const TOON_LIGHT_FEATURE_ADDED: u32 = TOON_LIGHT_FEATURE_RAMP_ROWS | TOON_LIGHT_FEATURE_SPECULAR_RAMP | TOON_LIGHT_FEATURE_RIM_SHADE | TOON_LIGHT_FEATURE_BACKLIGHT | TOON_LIGHT_FEATURE_ENVIRONMENT_DIFFUSE | TOON_LIGHT_FEATURE_LIGHT_PROBE_DIFFUSE | TOON_LIGHT_FEATURE_LIGHTMAP_DIFFUSE | TOON_LIGHT_FEATURE_LIGHTMAP_DIRECTION | TOON_LIGHT_FEATURE_AMBIENT_OCCLUSION_COLOR | TOON_LIGHT_FEATURE_RIM_LIFT;
/// 점광 갈래 비트 셋. (스포트라이트, 거리 감쇠, 반지름, 원본 TOON_LIGHT_FEATURE_POINT_BITS)
const TOON_LIGHT_FEATURE_POINT_BITS: u32 = TOON_LIGHT_FEATURE_POINT_SPOT | TOON_LIGHT_FEATURE_POINT_DECAY | TOON_LIGHT_FEATURE_POINT_RANGE;
/// 해 그림자 거르기 두 비트. (Pcf3x3 이 둘 다 켠 것, 원본 TOON_LIGHT_FEATURE_SHADOW_BITS)
const TOON_LIGHT_FEATURE_SHADOW_BITS: u32 = TOON_LIGHT_FEATURE_SOFT_SHADOW | TOON_LIGHT_FEATURE_SHADOW_COMPARE;
/// 기본 몸이 지닌 빛 낱말의 모든 갈래. (원본 TOON_LIGHT_FEATURE_ALL, 더하는 갈래는 빼고, 지금 4095)
const TOON_LIGHT_FEATURE_ALL: u32 = ((1 << TOON_LIGHT_FEATURE_LIST.len()) - 1) & !TOON_LIGHT_FEATURE_ADDED;
/// 품질 항목 ToonFeatureMask 가 덜지 않는 그리기 갈래. (alphaTest 와 dissolve 는 버리기 문이라 빼면 구멍이 메워져 화면 뜻이 바뀐다, 원본 TOON_QUALITY_KEPT_DRAW_FEATURES)
/// - characterShadow 는 받는 그림자 판이 정한다. (빼면 칸을 나눈 판을 한 칸으로 읽는다, 캐릭터 칸은 품질 항목 CharacterShadowResolution 0 으로 끈다)
/// - uvMotion 은 텍스처를 읽는 자리다. (빼면 다른 그림이 된다)
const TOON_QUALITY_KEPT_DRAW_FEATURES: u32 = TOON_DRAW_FEATURE_ALPHA_TEST | TOON_DRAW_FEATURE_DISSOLVE | TOON_DRAW_FEATURE_CHARACTER_SHADOW | TOON_DRAW_FEATURE_UV_MOTION;
/// 품질 항목 ToonFeatureMask 가 덜지 않는 빛 갈래. (해 그림자 거르기 두 비트는 품질 항목 ShadowFilter 와 묶은 그림자 샘플러가 정한다, 원본 TOON_QUALITY_KEPT_LIGHT_FEATURES)
const TOON_QUALITY_KEPT_LIGHT_FEATURES: u32 = TOON_LIGHT_FEATURE_SHADOW_BITS;
/// 품질 덜기 값에서 그리기 낱말을 가르는 배수. (값 = 그리기 낱말 비트 x 이 값 + 빛 낱말 비트, 몸 변형 열쇠와 같은 꼴, Shader::read_variant_key, 원본 TOON_LIGHT_FEATURE_KEY_SCALE)
const TOON_FEATURE_QUALITY_KEY_SCALE: u64 = SHADER_VARIANT_KEY_SCALE;
/// 품질 덜기 값의 가장 큰 값. (2^53 - 1, 원본 Number.MAX_SAFE_INTEGER, 넘으면 이 값으로 본다)
const TOON_FEATURE_QUALITY_MAXIMUM: u64 = 9007199254740991;

//==============================================================================
/// 그리기 갈래 자리마다의 비트 짓기. (프로그램 칸 비트를 건너뛰고 낮은 비트부터, 툰 셰이더가 reserved_material_keyword_mask 로 주는 비트와 같다)
//==============================================================================
const fn read_toon_draw_feature_bit_list() -> [u32; TOON_DRAW_FEATURE_LIST.len()] {
	let mut bit_list = [0u32; TOON_DRAW_FEATURE_LIST.len()];
	let mut feature_index = 0;
	let mut bit_index = 0;
	while feature_index < bit_list.len() {
		let bit = 1u32 << bit_index;
		if TOON_PROGRAM_SLOT_BITS & bit == 0 {
			bit_list[feature_index] = bit;
			feature_index += 1;
		}
		bit_index += 1;
	}
	bit_list
}

//==============================================================================
/// 모든 그리기 갈래 비트 짓기. (TOON_DRAW_FEATURE_BIT_LIST 를 모두 켠 낱말)
//==============================================================================
const fn read_toon_draw_feature_all() -> u32 {
	let bit_list = read_toon_draw_feature_bit_list();
	let mut mask = 0;
	let mut index = 0;
	while index < bit_list.len() {
		mask |= bit_list[index];
		index += 1;
	}
	mask
}

//==============================================================================
/// 품질 항목 ToonFeatureMask 를 덜 그리기 낱말과 빛 낱말로 풀기. (원본 readQualityFeatureMasks, 값 = 그리기 낱말 비트 x 4194304 + 빛 낱말 비트)
/// - 모르는 비트와 덜지 않는 갈래(alphaTest, dissolve, characterShadow, uvMotion, 해 그림자 거르기 두 비트)는 버린다.
/// - 기대는 갈래도 같이 던다. 램프 텍스처(rampTexture)를 덜면 그 줄(rampRows)을, 램프 줄을 덜면 컨트롤 텍스처 G 줄 고르기(rampRowControl)를, 하이라이트(specular)를 덜면 반사 램프(specularRamp)를,
///   매트캡(matcap)을 덜면 매트캡 꼴(matcapTransform)과 매트캡 전용 노멀 맵(matcapNormalTexture)을, 림(rim)을 덜면 림 들기(rimLift)를 던다.
///
/// # 돌려줌
/// (덜 그리기 낱말, 덜 빛 낱말).
//==============================================================================
fn read_quality_feature_masks(toon_feature_mask: u64) -> (u32, u32) {
	let (material_keyword_mask, scene_keyword_mask) = Shader::read_variant_keyword_masks(toon_feature_mask.min(TOON_FEATURE_QUALITY_MAXIMUM));
	let mut draw_mask = (material_keyword_mask & (TOON_DRAW_FEATURE_ALL | TOON_DRAW_FEATURE_ADDED)) & !TOON_QUALITY_KEPT_DRAW_FEATURES;
	let mut light_mask = (scene_keyword_mask & (TOON_LIGHT_FEATURE_ALL | TOON_LIGHT_FEATURE_ADDED)) & !TOON_QUALITY_KEPT_LIGHT_FEATURES;
	if light_mask & TOON_LIGHT_FEATURE_RAMP_TEXTURE != 0 {
		light_mask |= TOON_LIGHT_FEATURE_RAMP_ROWS;
	}
	if light_mask & TOON_LIGHT_FEATURE_SPECULAR != 0 {
		light_mask |= TOON_LIGHT_FEATURE_SPECULAR_RAMP;
	}
	if light_mask & TOON_LIGHT_FEATURE_RIM != 0 {
		light_mask |= TOON_LIGHT_FEATURE_RIM_LIFT;
	}
	if light_mask & TOON_LIGHT_FEATURE_RAMP_ROWS != 0 {
		draw_mask |= TOON_DRAW_FEATURE_RAMP_ROW_CONTROL;
	}
	if draw_mask & TOON_DRAW_FEATURE_MATCAP != 0 {
		draw_mask |= TOON_DRAW_FEATURE_MATCAP_TRANSFORM | TOON_DRAW_FEATURE_MATCAP_NORMAL_TEXTURE;
	}
	(draw_mask, light_mask)
}

//==============================================================================
/// 빛 반응의 램프 쪽 더하는 갈래 비트. (원본 readRampFeatureMask, rampRows, specularRamp)
/// - rampRows 는 램프 텍스처가 있고 확산 줄이 둘 이상이거나 반사 줄이 있을 때다. (한 줄 텍스처는 지금 몸 그대로)
/// - specularRamp 는 하이라이트 세기가 0 보다 크고, 반사 램프 칸이 둘 이상이거나 램프 텍스처에 반사 줄이 있을 때다.
//==============================================================================
fn read_ramp_feature_mask(light_response: &ToonLightResponse, has_ramp_texture: bool, is_specular: bool) -> u32 {
	let ramp_texture_options = light_response.get_ramp_texture_options();
	let has_specular_rows = has_ramp_texture && ramp_texture_options.has_specular_rows;
	let is_ramp_rows = has_ramp_texture && (ramp_texture_options.row_count >= 2 || has_specular_rows);
	let is_specular_ramp = is_specular && (light_response.get_specular_ramp().positions.len() >= 2 || has_specular_rows);
	(if is_ramp_rows { TOON_LIGHT_FEATURE_RAMP_ROWS } else { 0 }) | (if is_specular_ramp { TOON_LIGHT_FEATURE_SPECULAR_RAMP } else { 0 })
}

//==============================================================================
/// 빛 반응의 가장자리 쪽 더하는 갈래 비트. (원본 readEdgeLightFeatureMask, rimShade, backlight, rimLift)
/// - rimShade 는 림 그늘 세기가 0 보다 클 때, backlight 는 역광 색의 어느 채널이 0 보다 클 때, rimLift 는 림 빛이 있고 림 들기가 0 이 아닐 때다.
//==============================================================================
fn read_edge_light_feature_mask(light_response: &ToonLightResponse) -> u32 {
	let is_backlight = light_response.get_backlight().color.iter().any(|value| *value > 0.0);
	let is_rim_lifted = light_response.get_rim_light().power > 0.0 && light_response.get_rim_lift() != 0.0;
	(if light_response.get_rim_shade().strength > 0.0 { TOON_LIGHT_FEATURE_RIM_SHADE } else { 0 }) | (if is_backlight { TOON_LIGHT_FEATURE_BACKLIGHT } else { 0 }) | (if is_rim_lifted { TOON_LIGHT_FEATURE_RIM_LIFT } else { 0 })
}

//==============================================================================
/// 바탕빛을 라이트맵이나 라이트 프로브나 환경맵으로 받는 갈래 비트. (원본 readEnvironmentFeatureMask, lightmapDiffuse 와 lightmapDirection, lightProbeDiffuse, environmentDiffuse)
/// - 라이트맵을 골랐고 이 그리기가 받을 라이트맵이 있으면 그것이 가장 앞선다.
/// - 라이트 프로브를 골랐고 장면 빛에 값이 든 무리가 있으면 그것이 앞선다.
/// - 빛 반응이 골랐고 장면 빛에 셈한 환경맵이 있으며 바탕빛 길이 구면 조화 함수일 때다. 환경맵의 준비는 빛 묶음의 판 번호에 들지 않아 그리기마다 본다.
//==============================================================================
fn read_environment_feature_mask(light_set: &ToonLightSet, lightmap: Option<&Lightmap>) -> u32 {
	if let Some(lightmap) = lightmap.filter(|_| light_set.get_light_response().is_lightmap_diffuse()) {
		let is_directional = light_set.get_light_environment().is_lightmap_directional() && lightmap.get_direction_texture().is_some();
		return TOON_LIGHT_FEATURE_LIGHTMAP_DIFFUSE | if is_directional { TOON_LIGHT_FEATURE_LIGHTMAP_DIRECTION } else { 0 };
	}
	if light_set.get_light_response().is_light_probe_diffuse() && light_set.get_light_environment().read_active_light_probes().is_some() {
		return TOON_LIGHT_FEATURE_LIGHT_PROBE_DIFFUSE;
	}
	if light_set.get_light_response().is_environment_diffuse() && light_set.get_light_environment().read_active_indirect_mode() == IndirectMode::SphericalHarmonics { TOON_LIGHT_FEATURE_ENVIRONMENT_DIFFUSE } else { 0 }
}

//==============================================================================
/// 장면 빛의 점광이 쓰는 갈래 비트. (원본 readPointFeatureMask, 셰이더에 넘기는 점광이 있으면 점광 고리 비트를 켜고, 그 수 안에서 스포트라이트, 거리 감쇠, 반지름 가운데 쓰는 빛이 하나라도 있으면 그 비트를 켠다)
/// - 점광이 하나도 없으면 점광 고리 비트를 끄고 세 비트는 모두 켠다. (고리를 통째로 빼니 세 비트는 글을 바꾸지 않는다, 열쇠를 하나로 모은다)
/// - 점광이 물체마다의 한도보다 많은 장면은 물체마다 고르는 빛이 달라 세 비트를 모두 켜고, 번호 목록을 도는 몸의 비트를 함께 싣는다. (원본은 요청의 isPointLightListed)
//==============================================================================
fn read_point_feature_mask(light_environment: &LightEnvironment) -> u32 {
	if light_environment.is_point_light_listed() {
		return TOON_LIGHT_FEATURE_POINT_LIGHTS | TOON_LIGHT_FEATURE_POINT_BITS | POINT_LIGHT_LIST_KEYWORD_BIT;
	}
	let point_lights = light_environment.get_point_lights();
	let point_light_count = light_environment.get_point_light_count();
	if point_light_count == 0 {
		return TOON_LIGHT_FEATURE_POINT_BITS;
	}
	let mut mask = TOON_LIGHT_FEATURE_POINT_LIGHTS;
	for point_light in point_lights.iter().take(point_light_count) {
		if point_light.direction.is_some() {
			mask |= TOON_LIGHT_FEATURE_POINT_SPOT;
		}
		if point_light.decay > 0.0 {
			mask |= TOON_LIGHT_FEATURE_POINT_DECAY;
		}
		if point_light.range > 0.0 {
			mask |= TOON_LIGHT_FEATURE_POINT_RANGE;
		}
	}
	mask
}

//==============================================================================
/// 점광 고리를 끈 빛 낱말에서 번호 목록의 비트도 끄기. (고리가 없으면 목록도 없다, 원본 isPointLightListedDraw 의 앞 조건)
//==============================================================================
fn trim_point_light_list(light_feature_mask: u32) -> u32 {
	if light_feature_mask & TOON_LIGHT_FEATURE_POINT_LIGHTS == 0 { light_feature_mask & !POINT_LIGHT_LIST_KEYWORD_BIT } else { light_feature_mask }
}

//==============================================================================
/// 해 그림자 거르기의 빛 낱말 비트 걸기. (softShadow, shadowCompare 두 비트를 거르기대로 바꾼다, 원본 applyShadowFilterFeatureBits)
/// - Hard 는 softShadow 를 끄고, PCSS 는 shadowCompare 를 끄고, Pcf3x3 은 둘 다 켠다.
//==============================================================================
fn apply_shadow_filter_feature_bits(light_feature_mask: u32, shadow_filter: ShadowFilter) -> u32 {
	let shared_mask = light_feature_mask | TOON_LIGHT_FEATURE_SHADOW_BITS;
	match shadow_filter {
		ShadowFilter::Hard => {
			shared_mask & !TOON_LIGHT_FEATURE_SOFT_SHADOW
		}
		ShadowFilter::Pcss16 | ShadowFilter::Pcss32 => {
			shared_mask & !TOON_LIGHT_FEATURE_SHADOW_COMPARE
		}
		ShadowFilter::Pcf3x3 => {
			shared_mask
		}
	}
}

//==============================================================================
/// 프로그램 칸 비트. (모프 타깃과 LOD 교차 페이드, 칸 열쇠의 셋째 자리, TOON_PROGRAM_SLOT_BITS 가운데 켠 것)
//==============================================================================
fn read_program_slot(is_morphed: bool, is_lod_faded: bool) -> u32 {
	(if is_morphed { TOON_DRAW_FEATURE_MORPH } else { 0 }) | (if is_lod_faded { TOON_DRAW_FEATURE_LOD_FADE } else { 0 })
}

//==============================================================================
/// 두 낱말이 모든 갈래를 켰는지. (원본 isFullFeatureMask, 그렇면 갈래를 지우지 않은 기본 몸 프로그램을 쓴다, 모프 비트와 LOD 교차 페이드 비트는 보지 않는다)
/// - 더하는 갈래(TOON_DRAW_FEATURE_ADDED, TOON_LIGHT_FEATURE_ADDED)를 켠 낱말은 기본 몸이 아니다. (기본 몸에 그 글이 없다)
/// - 점광 번호 목록을 도는 몸도 기본 몸이 아니다.
//==============================================================================
fn is_full_feature_mask(feature_mask: u32, light_feature_mask: u32) -> bool {
	feature_mask & TOON_DRAW_FEATURE_ADDED == 0 && light_feature_mask & (TOON_LIGHT_FEATURE_ADDED | POINT_LIGHT_LIST_KEYWORD_BIT) == 0 && TOON_SHADER.with(|shader| shader.is_full_keyword_mask(feature_mask | TOON_DRAW_FEATURE_ADDED, light_feature_mask | TOON_LIGHT_FEATURE_ADDED))
}

//==============================================================================
/// 점광 세 갈래(스포트라이트, 거리 감쇠, 반지름)를 모두 켠 빛 낱말. (원본 readWidePointFeatureMask, 점광 고리를 켠 낱말만 넓히고, 끈 낱말은 그대로)
/// - 넓힌 변형은 좁힌 변형과 같은 화면이다. (세 갈래는 빛마다의 값으로 다시 가른다) 좁힌 변형이 아직 없을 때 대신 그린다. (ensure_solid_variant)
//==============================================================================
fn read_wide_point_feature_mask(light_feature_mask: u32) -> u32 {
	if light_feature_mask & TOON_LIGHT_FEATURE_POINT_LIGHTS == 0 {
		return light_feature_mask;
	}
	light_feature_mask | TOON_LIGHT_FEATURE_POINT_BITS
}

//==============================================================================
/// 점광 고리 비트를 뒤집은 빛 낱말. (원본 readPointLightsTwinMask, 미리 짓기가 점광이 나타나거나 사라질 때의 몸을 함께 짓는다, 점광 세 갈래는 모두 켠다)
/// - 켜는 쪽은 넓힌 변형이라 점광이 나타난 첫 그리기가 그것으로 그린다. 끄는 쪽은 점광이 없는 빛 묶음의 낱말과 같다. (read_point_feature_mask)
//==============================================================================
fn read_point_lights_twin_mask(light_feature_mask: u32) -> u32 {
	((light_feature_mask & !POINT_LIGHT_LIST_KEYWORD_BIT) ^ TOON_LIGHT_FEATURE_POINT_LIGHTS) | TOON_LIGHT_FEATURE_POINT_BITS
}

//==============================================================================
/// 미리 지을 변형 목록에 점광 고리 비트를 뒤집은 짝 더하기. (원본 expandPrewarmRequests 의 끝, 같은 열쇠는 한 번만)
/// - 점광이 처음 나타나거나 모두 사라지는 프레임의 첫 그리기에서 몸을 짓느라 끊기지 않게 한다. (유니티 ShaderVariantCollection 에 추가 빛 키워드를 켠 것과 끈 것을 같이 넣는 꼴)
/// - quality_light_feature_mask 는 품질 덜기가 덜어 낸 빛 갈래다. (짝에서도 끈다)
//==============================================================================
fn append_point_lights_twins(program_requests: &mut ToonProgramRequests, quality_light_feature_mask: u32) {
	let request_key = |request: &ToonProgramRequest| (request.material.map(|material| material.get_id()).unwrap_or(0), request.instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), request.feature_mask, request.light_feature_mask, request.is_morphed, request.read_depth_variant(), request.outline_feature_mask, request.is_lod_faded);
	let mut key_set: std::collections::HashSet<(u32, u32, Option<u32>, u32, bool, u32, u32, bool)> = program_requests.request_list.iter().map(request_key).collect();
	let expanded_count = program_requests.request_list.len();
	for index in 0..expanded_count {
		let request = &program_requests.request_list[index];
		let Some(feature_mask) = request.feature_mask else {
			continue;
		};
		let twin = ToonProgramRequest { material: request.material, instance_layout: request.instance_layout, feature_mask: Some(feature_mask), light_feature_mask: read_point_lights_twin_mask(request.light_feature_mask) & !quality_light_feature_mask, is_morphed: request.is_morphed, is_lod_faded: request.is_lod_faded, is_shadow_alpha_tested: request.is_shadow_alpha_tested, is_shadow_dissolved: request.is_shadow_dissolved, outline_feature_mask: request.outline_feature_mask };
		if key_set.insert(request_key(&twin)) {
			program_requests.request_list.push(twin);
		}
	}
}

/// 몸 조각 셰이더의 내장 샘플러. (원본 TOON_BUILTIN_SAMPLER_LIST, keyword 갈래가 켜져 있으면 프로그램이 쓴다, requires 가 있으면 그 갈래도 켜져야 쓴다, 차례는 알림 글의 차례)
/// - 셰이더가 샘플러를 읽는 자리의 갈래 조건과 같아야 한다. (유니폼 한도 시험이 갈래 조합마다 이 셈과 링크한 프로그램의 활성 샘플러 수를 견준다)
/// - 같은 샘플러를 여러 갈래가 쓰면 같은 이름의 칸을 갈래마다 둔다. (셰이더가 이름마다 한 번 센다)
const TOON_BUILTIN_SAMPLER_LIST: [ShaderSampler<'static>; 21] = [
	ShaderSampler { name: "rampTexture", keyword: "rampTexture", requires: None },
	ShaderSampler { name: "shadowTexture", keyword: "shadow", requires: None },
	ShaderSampler { name: "localShadowTexture", keyword: "shadow", requires: Some("pointLights") },
	ShaderSampler { name: "baseColorTexture", keyword: "baseTexture", requires: None },
	ShaderSampler { name: "emissiveTexture", keyword: "emissiveTexture", requires: None },
	ShaderSampler { name: "decalTexture", keyword: "decalTexture", requires: None },
	ShaderSampler { name: "matcapTexture", keyword: "matcap", requires: None },
	ShaderSampler { name: "angelRingTexture", keyword: "angelRing", requires: None },
	ShaderSampler { name: "normalMapTexture", keyword: "normalMap", requires: None },
	ShaderSampler { name: "surfaceMaskTexture", keyword: "maskTexture", requires: None },
	ShaderSampler { name: "shadeColorTexture", keyword: "shadeColorTexture", requires: None },
	ShaderSampler { name: "faceShadowTexture", keyword: "faceShadowTexture", requires: None },
	ShaderSampler { name: "controlTexture", keyword: "hairShiftTexture", requires: Some("hairHighlight") },
	// 컨트롤 텍스처 G 로 램프 줄 고르기. (머리카락 이동과 같은 유닛)
	ShaderSampler { name: "controlTexture", keyword: "rampRowControl", requires: Some("rampRows") },
	// 매트캡 전용 노멀 맵.
	ShaderSampler { name: "matcapNormalTexture", keyword: "matcapNormalTexture", requires: Some("matcap") },
	// 해칭 무늬.
	ShaderSampler { name: "hatchingTexture", keyword: "hatching", requires: None },
	// 컨트롤 텍스처 B 로 시차 높이. (머리카락 이동, 램프 줄 고르기와 같은 유닛)
	ShaderSampler { name: LIGHTMAP_SAMPLER_NAME, keyword: "lightmapDiffuse", requires: None },
	ShaderSampler { name: LIGHTMAP_DIRECTION_SAMPLER_NAME, keyword: "lightmapDirection", requires: Some("lightmapDiffuse") },
	ShaderSampler { name: "controlTexture", keyword: "parallax", requires: None },
	// 텍스처 좌표 움직임의 마스크.
	ShaderSampler { name: "uvMotionMaskTexture", keyword: "uvMotion", requires: None },
	// 컨트롤 텍스처 A 로 디졸브 마스크. (같은 유닛, 모드는 유니폼이라 마스크가 아니어도 선언된다)
	ShaderSampler { name: "controlTexture", keyword: "dissolve", requires: None },
];

thread_local! {
	/// 툰 셰이더. (원본 TOON_SHADER, ShaderLibrary 의 "vanilla/toon", 재질 키워드는 그리기 낱말, 장면 키워드는 빛 낱말, 패스는 몸, 바깥선 껍데기, 그림자 깊이, 깊이와 노멀)
	/// - 꺼진 키워드는 TOON_FEATURE_DEFINE_LIST 차례로 TOON_NO_ 정의가 된다. (compose_toon_program_sources 의 disabled_features)
	/// - shadow_caster 패스의 알파 시험(is_alpha_tested)은 alpha_cutoff 를 준 그리기의 그림자 깊이다. (유니티 URP ShadowCaster 의 _ALPHATEST_ON)
	static TOON_SHADER: Rc<Shader> = Rc::new(Shader::new(ShaderDescription {
		name: "vanilla/toon",
		pass_list: &[ShaderPass::Forward, ShaderPass::Outline, ShaderPass::ShadowCaster, ShaderPass::FakeShadow, ShaderPass::HairShadow, ShaderPass::DepthNormals],
		material_keyword_list: &TOON_DRAW_FEATURE_LIST,
		scene_keyword_list: &TOON_LIGHT_FEATURE_LIST,
		keyword_order: &TOON_FEATURE_DEFINE_LIST,
		sampler_list: &TOON_BUILTIN_SAMPLER_LIST,
		reserved_material_keyword_mask: TOON_PROGRAM_SLOT_BITS,
		compose_sources: Some(compose_toon_shader_sources),
		..ShaderDescription::default()
	}));
}

//==============================================================================
/// 툰 셰이더. (ShaderLibrary 가 엔진 셰이더를 넣을 때 부른다)
//==============================================================================
pub(crate) fn read_toon_shader() -> Rc<Shader> {
	TOON_SHADER.with(Rc::clone)
}

/// 모서리 어둠 몸 프로그램(TOON_AMBIENT_OCCLUSION)만 쓰는 샘플러. (원본 TOON_AMBIENT_OCCLUSION_SAMPLER_NAME)
const TOON_AMBIENT_OCCLUSION_SAMPLER_NAME: &str = "ambientOcclusionTexture";

//==============================================================================
/// 몸 조각 셰이더가 한 프로그램에서 쓸 수 있는 샘플러 수. (원본 TOON_MAXIMUM_SOLID_SAMPLERS)
/// - GL 3.3 의 GL_MAX_TEXTURE_IMAGE_UNITS 최솟값이 16 이다. (원본 WebGL2 의 MAX_TEXTURE_IMAGE_UNITS 최솟값도 16 이라 같은 한도)
///   데스크탑 GPU 는 32 라 넘어도 돌지만 16 인 기기(맥의 크롬, 모바일)는 링크에 실패한다. 렌더러는 기기와 상관없이 이 값으로 센다.
/// - 머티리얼 텍스처(ToonMaterial 유니폼 조각의 sampler)와 그 그리기가 켠 내장 샘플러를 더해 넘으면 그 그리기를 건너뛰고 알린다. (read_toon_solid_sampler_count)
//==============================================================================
pub const TOON_MAXIMUM_SOLID_SAMPLERS: usize = SHADER_MAXIMUM_SAMPLERS;

//==============================================================================
/// 두 낱말이 켠 내장 샘플러 수. (원본 readBuiltinSamplerCount, 모서리 어둠은 빼고, 툰 셰이더의 read_sampler_count)
//==============================================================================
fn read_builtin_sampler_count(feature_mask: u32, light_feature_mask: u32) -> usize {
	TOON_SHADER.with(|shader| shader.read_sampler_count(feature_mask, light_feature_mask))
}

//==============================================================================
/// 두 낱말이 켠 내장 샘플러 이름. (원본 readBuiltinSamplerNames, 알림 글, 모서리 어둠은 빼고)
//==============================================================================
fn read_builtin_sampler_names(feature_mask: u32, light_feature_mask: u32) -> Vec<String> {
	TOON_SHADER.with(|shader| shader.read_sampler_name_list(feature_mask, light_feature_mask).into_iter().map(String::from).collect())
}

/// 모든 갈래를 켠 몸 프로그램의 내장 샘플러 수. (원본 TOON_FULL_BUILTIN_SAMPLER_COUNT, 모서리 어둠과 더하는 갈래의 샘플러는 빼고, 샘플러 이름마다 하나)
const TOON_FULL_BUILTIN_SAMPLER_COUNT: usize = read_unique_sampler_name_count(&TOON_BUILTIN_SAMPLER_LIST);

//==============================================================================
/// 두 글이 같은지. (const fn 에서 쓰는 바이트 견주기)
//==============================================================================
const fn is_same_text(first: &str, second: &str) -> bool {
	let first_bytes = first.as_bytes();
	let second_bytes = second.as_bytes();
	if first_bytes.len() != second_bytes.len() {
		return false;
	}
	let mut index = 0;
	while index < first_bytes.len() {
		if first_bytes[index] != second_bytes[index] {
			return false;
		}
		index += 1;
	}
	true
}

//==============================================================================
/// 더하는 갈래 이름인지. (TOON_ADDED_FEATURE_LIST, const fn 에서 쓴다)
//==============================================================================
const fn is_added_feature_name(name: &str) -> bool {
	let mut index = 0;
	while index < TOON_ADDED_FEATURE_LIST.len() {
		if is_same_text(TOON_ADDED_FEATURE_LIST[index], name) {
			return true;
		}
		index += 1;
	}
	false
}

//==============================================================================
/// 샘플러 칸이 모든 갈래를 켠 몸(TOON_DRAW_FEATURE_ALL, TOON_LIGHT_FEATURE_ALL)에 드는지. (더하는 갈래가 켜는 칸과 더하는 갈래에 기대는 칸은 들지 않는다, 원본 readBuiltinSamplerCount(TOON_DRAW_FEATURE_ALL, TOON_LIGHT_FEATURE_ALL) 와 같다)
//==============================================================================
const fn is_full_body_sampler(sampler: &ShaderSampler<'static>) -> bool {
	if is_added_feature_name(sampler.keyword) {
		return false;
	}
	match sampler.requires {
		Some(requires) => {
			!is_added_feature_name(requires)
		}
		None => {
			true
		}
	}
}

//==============================================================================
/// 샘플러 칸 목록에서 모든 갈래를 켠 몸이 쓰는 서로 다른 이름 수. (같은 샘플러를 여러 갈래가 쓰는 칸은 한 번 센다, 더하는 갈래의 칸은 빼고)
//==============================================================================
const fn read_unique_sampler_name_count(sampler_list: &[ShaderSampler<'static>]) -> usize {
	let mut count = 0;
	let mut index = 0;
	while index < sampler_list.len() {
		let mut is_counted = !is_full_body_sampler(&sampler_list[index]);
		let mut previous_index = 0;
		while previous_index < index {
			if is_full_body_sampler(&sampler_list[previous_index]) && is_same_text(sampler_list[previous_index].name, sampler_list[index].name) {
				is_counted = true;
			}
			previous_index += 1;
		}
		if !is_counted {
			count += 1;
		}
		index += 1;
	}
	count
}

//==============================================================================
/// 머티리얼의 샘플러 수. (원본 readMaterialSamplerCount, None 이면 0)
//==============================================================================
fn read_material_sampler_count(material: Option<&ToonMaterial>) -> usize {
	material.map(|material| material.get_sampler_count()).unwrap_or(0)
}

//==============================================================================
/// 몸 조각 셰이더가 쓸 샘플러 수. (원본 readToonSolidSamplerCount, compose_toon_program_sources 와 같은 인자로 지은 몸 프로그램, 머티리얼 텍스처와 내장 샘플러를 더한 것)
/// - TOON_MAXIMUM_SOLID_SAMPLERS 를 넘는 조합은 렌더러가 짓지 않고 그 그리기를 건너뛰며 알린다. 게임이 머티리얼을 짤 때 미리 셀 수 있다.
/// - 머티리얼 텍스처는 유니폼 조각의 sampler 선언을 센다. (ToonMaterial::get_sampler_count, 쓰지 않는 선언도 센다)
/// - 내장 샘플러는 지우지 않은 갈래가 쓰는 것이다. 모든 갈래를 켠 몸은 13 개(모서리 어둠이면 14 개)라 머티리얼 텍스처는 셋(둘)까지 쓸 수 있고, 그리기가 켠 갈래가 적으면 그만큼 더 쓸 수 있다.
///
/// # 인자
/// - `material`: 셰이더 조각을 끼울 머티리얼. (None 이면 빈 조각)
/// - `is_ambient_occlusion`: 모서리 어둠 몸 프로그램인지.
/// - `disabled_features`: 지울 기능 갈래. (compose_toon_program_sources 의 disabled_features, 모르는 이름은 패닉한다)
///
/// # 돌려줌
/// 몸 조각 셰이더가 쓰는 샘플러 수.
///
/// # 예제
/// 텍스처 넷을 쓰는 머티리얼이 몇 갈래까지 같이 켤 수 있는지 세기
/// ```rust
/// use vanilla::{read_toon_solid_sampler_count, ToonMaterial, ToonMaterialChunks, TOON_MAXIMUM_SOLID_SAMPLERS};
///
/// let material = ToonMaterial::new(ToonMaterialChunks { name: String::from("layered"), uniform_chunk: String::from("uniform sampler2D layerTextures[4];\n"), ..ToonMaterialChunks::default() });
/// let all_features = read_toon_solid_sampler_count(Some(&material), false, &[]);
/// let plain = read_toon_solid_sampler_count(Some(&material), false, &["baseTexture", "emissiveTexture", "decalTexture", "matcap", "angelRing", "normalMap", "maskTexture", "shadeColorTexture", "faceShadowTexture", "hairHighlight", "hairShiftTexture"]);
/// assert_eq!(all_features, 17);
/// assert_eq!(plain, 7);
/// assert!(plain <= TOON_MAXIMUM_SOLID_SAMPLERS);
/// ```
//==============================================================================
pub fn read_toon_solid_sampler_count(material: Option<&ToonMaterial>, is_ambient_occlusion: bool, disabled_features: &[&str]) -> usize {
	read_toon_solid_sampler_count_with_enabled_features(material, is_ambient_occlusion, disabled_features, &[])
}

//==============================================================================
/// 더하는 갈래를 넣은 몸 조각 셰이더가 쓸 샘플러 수. (원본 readToonSolidSamplerCount 의 넷째 인자 enabledFeatures 를 준 것, compose_toon_program_sources_with_enabled_features 와 같은 인자로 지은 몸)
/// - 더하는 갈래는 enabled_features 에 준 것만 센다. (rampRowControl 과 parallax 는 컨트롤 텍스처를 읽지만 머리카락 이동과 같은 샘플러라 같이 켜도 하나다, hatching 은 해칭 무늬 하나를 더한다)
///
/// # 인자
/// - `material`: 셰이더 조각을 끼울 머티리얼. (None 이면 빈 조각)
/// - `is_ambient_occlusion`: 모서리 어둠 몸 프로그램인지.
/// - `disabled_features`: 지울 기능 갈래. (모르는 이름은 패닉한다)
/// - `enabled_features`: 넣을 더하는 갈래. (모르는 이름은 패닉한다)
///
/// # 돌려줌
/// 몸 조각 셰이더가 쓰는 샘플러 수.
///
/// # 예제
/// 머리카락 이동을 지운 몸에 컨트롤 텍스처 G 줄 고르기를 넣으면 컨트롤 텍스처 하나가 다시 든다
/// ```rust
/// use vanilla::{read_toon_solid_sampler_count, read_toon_solid_sampler_count_with_enabled_features};
///
/// let without_shift = read_toon_solid_sampler_count(None, false, &["hairShiftTexture"]);
/// assert_eq!(without_shift, 12);
/// assert_eq!(read_toon_solid_sampler_count_with_enabled_features(None, false, &["hairShiftTexture"], &["rampRowControl", "rampRows"]), 13);
/// assert_eq!(read_toon_solid_sampler_count_with_enabled_features(None, false, &[], &["rampRowControl", "rampRows", "specularRamp"]), 13);
/// ```
///
/// # Panics
/// disabled_features 나 enabled_features 에 모르는 이름이 있으면 패닉한다. (원본은 던진다)
//==============================================================================
pub fn read_toon_solid_sampler_count_with_enabled_features(material: Option<&ToonMaterial>, is_ambient_occlusion: bool, disabled_features: &[&str], enabled_features: &[&str]) -> usize {
	let mut feature_mask = TOON_DRAW_FEATURE_ALL;
	let mut light_feature_mask = TOON_LIGHT_FEATURE_ALL;
	for feature in enabled_features {
		if !TOON_ADDED_FEATURE_LIST.contains(feature) {
			panic!("unknown toon shader added feature: {}", feature);
		}
	}
	for feature in read_active_added_features(enabled_features, disabled_features) {
		if let Some(index) = TOON_DRAW_FEATURE_LIST.iter().position(|name| *name == feature) {
			feature_mask |= TOON_DRAW_FEATURE_BIT_LIST[index];
		}
		else if let Some(index) = TOON_LIGHT_FEATURE_LIST.iter().position(|name| *name == feature) {
			light_feature_mask |= 1 << index;
		}
	}
	for feature in disabled_features {
		if let Some(index) = TOON_DRAW_FEATURE_LIST.iter().position(|name| name == feature) {
			feature_mask &= !TOON_DRAW_FEATURE_BIT_LIST[index];
		}
		else if let Some(index) = TOON_LIGHT_FEATURE_LIST.iter().position(|name| name == feature) {
			light_feature_mask &= !(1 << index);
		}
		else {
			panic!("unknown toon shader feature: {}", feature);
		}
	}
	read_material_sampler_count(material) + read_builtin_sampler_count(feature_mask, light_feature_mask) + if is_ambient_occlusion { 1 } else { 0 }
}

/// 몸 조각 셰이더의 재질 블록. (그리기마다 값이 같은 블록 하나, 바인딩 MATERIAL_BLOCK_BINDING, 알파 시험 그림자 깊이 조각 셰이더도 같은 블록을 읽는다, 원본 MATERIAL_BLOCK_CHUNK)
macro_rules! material_block_chunk {
	() => {
		"layout(std140) uniform ToonDrawMaterial {
	vec4 tintColor;
	vec4 emissiveColor;
	vec4 uvTransform;
	vec4 decalUvTransform;
	vec4 decalColor;
	vec4 angelRingSettings;
	vec3 textureEnabled;
	float tintAmount;
	vec3 matcapSettings;
	float alpha;
	vec3 angelRingColor;
	float glowScale;
	vec2 highlightScale;
	float colorScale;
	float softEdge;
	float alphaCutoff;
	float premultipliedOutput;
	float receivesShadow;
	float shadeOffset;
	vec4 normalSettings;
	vec4 surfaceSettings;
	vec4 faceForwardSettings;
	vec4 faceRightSettings;
	vec4 hairHighlightColor;
	vec4 hairHighlightSecondaryColor;
	vec4 hairHighlightShape;
	vec4 hairHighlightSettings;
};
"
	};
}

/// 색 공간 바꾸기와 내보내기. (toLinear, toSurfaceColor, toOutput, 프레임 블록의 hdrOutput, 여러 셰이딩 모형의 몸 조각 셰이더가 같이 쓴다, meshshaders.rs)
macro_rules! color_space_chunk {
	() => {
		"#ifdef VANILLA_COLOR_SPACE_LINEAR
vec3 toLinear(vec3 color) {
	vec3 value = max(color, vec3(0.0));
	return mix(value / 12.92, pow((value + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), value));
}
vec3 toSurfaceColor(vec3 color) {
	return toLinear(color);
}
vec3 toOutput(vec3 color) {
	if (hdrOutput > 0.5) {
		return max(color, vec3(0.0));
	}
	vec3 value = clamp(color, 0.0, 1.0);
	return mix(value * 12.92, 1.055 * pow(value, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), value));
}
#else
vec3 toLinear(vec3 color) {
	return pow(color, vec3(2.2));
}
vec3 toSurfaceColor(vec3 color) {
	return color;
}
vec3 toOutput(vec3 color) {
	if (hdrOutput > 0.5) {
		return max(color, vec3(0.0));
	}
	return pow(clamp(color, 0.0, 1.0), vec3(1.0 / 2.2));
}
#endif
"
	};
}
pub(crate) const COLOR_SPACE_CHUNK: &str = color_space_chunk!();

/// 해 그림자 받기. (readShadow, TOON_USES_SOFT_SHADOW 와 TOON_NO_SHADOW_COMPARE 를 부르는 셰이더가 정한다)
macro_rules! sun_shadow_chunk {
	() => {
		"float readShadow() {
	if (shadowEnabled < 0.5) {
		return 1.0;
	}
	vec3 projected = lightSpacePosition.xyz / lightSpacePosition.w * 0.5 + 0.5;
	if (projected.x < 0.0 || projected.x > 1.0 || projected.y < 0.0 || projected.y > 1.0 || projected.z > 1.0) {
		return 1.0;
	}
#ifdef TOON_NO_SHADOW_COMPARE
	return mix(1.0, readPercentageCloserSoftShadow(shadowTexture, projected, shadowTexelSize, shadowFilterSettings, gl_FragCoord.xy), shadowStrength);
#else
	if (!TOON_USES_SOFT_SHADOW) {
		return mix(1.0, texture(shadowTexture, projected), shadowStrength);
	}
	float lit = 0.0;
	for (int offsetY = -1; offsetY <= 1; ++offsetY) {
		for (int offsetX = -1; offsetX <= 1; ++offsetX) {
			lit += textureLod(shadowTexture, vec3(projected.xy + vec2(float(offsetX), float(offsetY)) * shadowTexelSize, projected.z), 0.0);
		}
	}
	return mix(1.0, lit / 9.0, shadowStrength);
#endif
}
"
	};
}
pub(crate) const SUN_SHADOW_CHUNK: &str = sun_shadow_chunk!();

/// 면에서 카메라 쪽 방향. (원근은 눈의 자리에서, 직교는 보는 방향)
macro_rules! view_direction_chunk {
	() => {
		"vec3 readViewDirection() {
	if (cameraPosition.w > 0.5) {
		return normalize(cameraPosition.xyz - worldPosition);
	}
	return -cameraForward;
}
"
	};
}
pub(crate) const VIEW_DIRECTION_CHUNK: &str = view_direction_chunk!();

/// 모서리 어둠 텍스처 읽기. (TOON_AMBIENT_OCCLUSION 이 없으면 1)
macro_rules! ambient_occlusion_chunk {
	() => {
		"float readAmbientOcclusion() {
#ifdef TOON_AMBIENT_OCCLUSION
	if (alpha * tintColor.a < 1.0) {
		return 1.0;
	}
	vec4 occlusion = texelFetch(ambientOcclusionTexture, ivec2(gl_FragCoord.xy - ambientOcclusionOrigin), 0);
	float depth = dot(floor(occlusion.gba * 255.0 + 0.5), vec3(65536.0, 256.0, 1.0)) / 16777215.0;
	return abs(depth - gl_FragCoord.z) <= 0.0000153 ? occlusion.r : 1.0;
#else
	return 1.0;
#endif
}
"
	};
}
pub(crate) const AMBIENT_OCCLUSION_CHUNK: &str = ambient_occlusion_chunk!();

/// 보임(1 이면 트임)을 바탕빛에 곱할 색으로 바꾸기. (원본 AMBIENT_OCCLUSION_COLOR_GLSL, 색을 건 몸에만 넣는다, 툰과 Lit 이 같은 글)
/// - 고정 색이면 mix(색, 1, 보임) 이다. (가린 곳이 검정 대신 그 색이 된다, 붕괴3rd 의 "Anime style AO", <https://docswell.com/s/UnityJapan/KWLQP5-unite-tokyo-20183rd> 47 쪽 "HVS color shift")
/// - w 가 1 이면 다중 반사 G(A, ρ) = a A³ - b A² + c A, a = 2.0404 ρ - 0.3324, b = 4.7951 ρ - 0.6417, c = 2.7552 ρ + 0.6903 과 보임 가운데 큰 쪽이다. (ρ 는 바탕색)
///   밝은 바탕색은 가린 곳에서도 빛이 다시 튀어 덜 어둡고 제 색으로 물든다. (Jimenez, Wu, Pesce, Jarabo 2016 "Practical Realtime Strategies for Accurate Indirect Occlusion" 식 33, 모서리 어둠의 셈과 같은 논문)
/// - 보임이 1 이면 둘 다 정확히 1 이다. (식은 1 에서 0.9996 ~ 1.0001 이라 1 로 자른다)
macro_rules! ambient_occlusion_color_glsl {
	() => {
		"// 모서리 어둠의 색. (rgb 선형 색, w 1 이면 다중 반사)
uniform vec4 ambientOcclusionColor;
vec3 readAmbientOcclusionColor(float visibility, vec3 albedo) {
	if (ambientOcclusionColor.w > 0.5) {
		vec3 reflectance = clamp(albedo, 0.0, 1.0);
		vec3 cubicTerm = 2.0404 * reflectance - 0.3324;
		vec3 squareTerm = 4.7951 * reflectance - 0.6417;
		vec3 linearTerm = 2.7552 * reflectance + 0.6903;
		return min(max(vec3(visibility), ((visibility * cubicTerm - squareTerm) * visibility + linearTerm) * visibility), vec3(1.0));
	}
	return mix(ambientOcclusionColor.rgb, vec3(1.0), visibility);
}
"
	};
}
pub(crate) const AMBIENT_OCCLUSION_COLOR_GLSL: &str = ambient_occlusion_color_glsl!();

/// 모서리 어둠의 색 다듬기. (원본 readAmbientOcclusionColorValue, 채널마다 0 ~ 1)
pub(crate) fn read_ambient_occlusion_color_value(color: [f64; 3]) -> [f64; 3] {
	color.map(|value| value.clamp(0.0, 1.0))
}

/// 모서리 어둠의 색 갈래를 켤 값인지. (원본 isAmbientOcclusionColorUsed, 검정에 다중 반사 끔이면 지금 몸 그대로)
pub(crate) fn is_ambient_occlusion_color_used(color: [f64; 3], is_multi_bounce: bool) -> bool {
	is_multi_bounce || color.iter().any(|value| *value > 0.0)
}

/// 몸을 그리는 조각 셰이더의 머리. (유니폼, 표면과 빛 구조, 공용 함수)
const SOLID_FRAGMENT_HEAD: &str = concat!("#version 300 es
precision highp float;
precision highp sampler2DShadow;
", solid_feature_chunk!(), frame_block_chunk!(), "in vec3 worldPosition;
in vec3 localPosition;
in vec3 worldNormal;
in vec3 surfaceColor;
in vec2 surfaceMaterial;
in vec4 surfaceDetail;
in vec2 surfaceUv;
in vec2 surfaceUv1;
in vec4 surfaceTint;
in vec4 surfaceEmissive;
in vec4 lightSpacePosition;
uniform vec3 sunDirection;
uniform vec3 sunColor;
uniform vec3 skyColor;
uniform vec3 groundColor;
uniform vec3 fillDirection;
uniform vec3 fillColor;
uniform vec4 rimLight;
uniform vec2 rimShape;
uniform vec3 specularLight;
uniform vec3 specularColor;
uniform float energyNormalized;
uniform float lightIntensityLimit;
uniform int shadeStopCount;
uniform float shadeStopPositions[8];
uniform float shadeStopFeathers[8];
uniform vec3 shadeStopColors[8];
uniform float shadeHalfLambert;
uniform float rampTextureEnabled;
uniform sampler2D rampTexture;
uniform int pointLightCount;
uniform vec4 pointLightPositions[8];
uniform vec3 pointLightColors[8];
uniform vec3 pointLightShapes[8];
uniform vec4 pointLightSpots[8];
uniform vec2 pointLightCones[8];
uniform int pointLightCulledMask;
uniform sampler2DShadow localShadowTexture;
uniform vec4 lightColorUsage;
uniform vec3 lightColorUsageExtra;
uniform vec4 shadeRimLight;
#ifdef TOON_AMBIENT_OCCLUSION
uniform sampler2D ambientOcclusionTexture;
#endif
", material_block_chunk!(), "uniform sampler2D baseColorTexture;
uniform sampler2D emissiveTexture;
uniform sampler2D decalTexture;
uniform sampler2D matcapTexture;
uniform sampler2D angelRingTexture;
uniform sampler2D normalMapTexture;
uniform sampler2D surfaceMaskTexture;
uniform sampler2D shadeColorTexture;
uniform sampler2D faceShadowTexture;
uniform sampler2D controlTexture;
#ifdef TOON_NO_SHADOW_COMPARE
uniform highp sampler2D shadowTexture;
", shadow_pcss_glsl!(), "#else
uniform sampler2DShadow shadowTexture;
#endif
out vec4 fragmentColor;
const float RECIPROCAL_PI = 0.3183098862;
struct ToonSurface {
	vec3 baseColor;
	float alpha;
	vec3 emission;
	vec3 normal;
	float glow;
	bool isUnlit;
	vec4 detail;
	vec2 uv;
	vec2 uv1;
	vec3 localPosition;
	vec3 worldPosition;
	vec3 viewDirection;
	float shadeOffset;
	float specularMask;
	float rimMask;
	float matcapMask;
};
struct ToonLighting {
	vec3 irradiance;
	vec3 specular;
	vec3 rim;
	float shadow;
	float sunLevel;
};
", color_space_chunk!(), "float readLuminance(vec3 color) {
	return dot(color, vec3(0.2126, 0.7152, 0.0722));
}
float readLightIntensity(vec3 color) {
	return dot(color, vec3(0.299, 0.587, 0.114));
}
vec3 readLimitedDirectionalColor(vec3 color) {
	float energyScale = energyNormalized > 0.5 ? RECIPROCAL_PI : 1.0;
	return TOON_USES_INTENSITY_LIMIT ? clamp(color * energyScale, 0.0, 1.0) / energyScale : color;
}
vec3 readLimitedLocalColor(vec3 color) {
	float energyScale = energyNormalized > 0.5 ? RECIPROCAL_PI : 1.0;
	return TOON_USES_INTENSITY_LIMIT ? color * min(1.0, 1.0 / max(0.001, readLightIntensity(color * energyScale))) : color;
}
", sun_shadow_chunk!(), local_shadow_glsl!(), "vec3 readLightColor(vec3 color, float usage) {
	return mix(vec3(readLightIntensity(color)), color, usage);
}
float readToonCoordinate(float cosine, float offset) {
	return (shadeHalfLambert > 0.5 ? cosine * 0.5 + 0.5 : max(cosine, 0.0)) + offset;
}
vec3 readShadeRamp(float coordinate) {
	if (TOON_USES_RAMP_TEXTURE) {
#ifdef VANILLA_COLOR_SPACE_LINEAR
		return textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), 0.5), 0.0).rgb;
#else
		return toLinear(textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), 0.5), 0.0).rgb);
#endif
	}
	if (!TOON_USES_SHADE_STOPS) {
		return vec3(clamp(coordinate, 0.0, 1.0));
	}
	float edgeWidth = max(fwidth(coordinate), 0.0001);
	vec3 color = shadeStopColors[0];
	for (int index = 1; index < 8; ++index) {
		if (index >= shadeStopCount) {
			break;
		}
		float feather = max(shadeStopFeathers[index], edgeWidth);
		color = mix(color, shadeStopColors[index], clamp((coordinate - shadeStopPositions[index] + feather) / feather, 0.0, 1.0));
	}
	return color;
}
vec3 readShadeRampWithWidth(float coordinate, float edgeWidth) {
	if (TOON_USES_RAMP_TEXTURE) {
#ifdef VANILLA_COLOR_SPACE_LINEAR
		return textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), 0.5), 0.0).rgb;
#else
		return toLinear(textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), 0.5), 0.0).rgb);
#endif
	}
	if (!TOON_USES_SHADE_STOPS) {
		return vec3(clamp(coordinate, 0.0, 1.0));
	}
	vec3 color = shadeStopColors[0];
	for (int index = 1; index < 8; ++index) {
		if (index >= shadeStopCount) {
			break;
		}
		float feather = max(shadeStopFeathers[index], edgeWidth);
		color = mix(color, shadeStopColors[index], clamp((coordinate - shadeStopPositions[index] + feather) / feather, 0.0, 1.0));
	}
	return color;
}
vec2 readShadeLevelRange() {
	float bottom = 0.0;
	float top = 0.0;
	if (TOON_USES_RAMP_TEXTURE) {
#ifdef VANILLA_COLOR_SPACE_LINEAR
		bottom = readLuminance(textureLod(rampTexture, vec2(0.0, 0.5), 0.0).rgb);
		top = readLuminance(textureLod(rampTexture, vec2(1.0, 0.5), 0.0).rgb);
#else
		bottom = readLuminance(toLinear(textureLod(rampTexture, vec2(0.0, 0.5), 0.0).rgb));
		top = readLuminance(toLinear(textureLod(rampTexture, vec2(1.0, 0.5), 0.0).rgb));
#endif
	}
	else if (!TOON_USES_SHADE_STOPS) {
		return vec2(0.0);
	}
	else {
		bottom = readLuminance(shadeStopColors[0]);
		// 마지막 칸은 고리로 찾는다. (색 칸이 0 개일 때 동적 첨자 shadeStopColors[shadeStopCount - 1] 읽기가 아이폰 SE2 (A13) 의 GPU 프로세스를 죽였다)
		top = readLuminance(shadeStopColors[0]);
		for (int index = 1; index < 8; ++index) {
			if (index < shadeStopCount) {
				top = readLuminance(shadeStopColors[index]);
			}
		}
	}
	return vec2(bottom, top);
}
float readShadeLevelWithRange(vec3 rampColor, float cosine, vec2 range) {
	if (!TOON_USES_RAMP_TEXTURE && !TOON_USES_SHADE_STOPS) {
		return clamp(cosine, 0.0, 1.0);
	}
	return clamp((readLuminance(rampColor) - range.x) / max(range.y - range.x, 0.0001), 0.0, 1.0);
}
float readShadeLevel(vec3 rampColor, float cosine) {
	return readShadeLevelWithRange(rampColor, cosine, readShadeLevelRange());
}
float readToonSpecular(vec3 normal, vec3 toLight, vec3 viewDirection) {
	vec3 halfway = normalize(toLight + viewDirection);
	float blinn = pow(max(dot(normal, halfway), 0.0), specularLight.y);
	float edgeWidth = max(fwidth(blinn), 0.0001);
	return mix(smoothstep(0.5 - edgeWidth, 0.5 + edgeWidth, blinn), blinn, specularLight.z);
}
float readToonSpecularWithWidth(float blinn, float edgeWidth) {
	return mix(smoothstep(0.5 - edgeWidth, 0.5 + edgeWidth, blinn), blinn, specularLight.z);
}
", view_direction_chunk!(), ambient_occlusion_chunk!());

/// 몸을 그리는 조각 셰이더의 몸통. (표면 → 표면 조각 → 틴트 → 빛 → 빛 조각 → 합치기)
/// - 그늘 색 텍스처, 얼굴 그림자 맵, 머리카락 결 접선과 이동 잡음은 readSurface 가 읽어 아래 칸에 두고 빛 셈과 합치기가 쓴다.
///   (텍스처 읽기와 화면 미분을 모든 화소가 함께 도는 표면 셈에 모은다. 빛 셈은 빛 받지 않음 갈래 안이라 쿼드 이웃이 건너뛸 수 있다)
const SOLID_FRAGMENT_BODY: &str = "vec3 shadeColorTexel;
float faceLitAmount;
vec3 hairStrandTangent;
float hairShiftNoise;
// 화면 미분 접선 틀. (모형에 접선 어트리뷰트가 없어도 됨, Mikkelsen \"Bump Mapping Unparametrized Surfaces on the GPU\", 노멀 맵과 머리카락 결이 같이 쓴다)
// 열은 u 쪽 접선, v 쪽 접선, 노멀이다. 두 접선은 긴 쪽을 1 로 맞춘 같은 배다.
mat3 readTangentFrame(vec3 normal, vec2 uv) {
	vec3 positionDx = dFdx(worldPosition);
	vec3 positionDy = dFdy(worldPosition);
	vec2 uvDx = dFdx(uv);
	vec2 uvDy = dFdy(uv);
	vec3 crossDy = cross(positionDy, normal);
	vec3 crossDx = cross(normal, positionDx);
	vec3 tangent = crossDy * uvDx.x + crossDx * uvDy.x;
	vec3 bitangent = crossDy * uvDx.y + crossDx * uvDy.y;
	float frameScale = inversesqrt(max(max(dot(tangent, tangent), dot(bitangent, bitangent)), 1e-12));
	return mat3(tangent * frameScale, bitangent * frameScale, normal);
}
// 머리카락 한 겹의 툰 하이라이트. (Scheuermann, ATI 2004 \"Hair Rendering and Shading\": 접선을 노멀 쪽으로 옮겨 Kajiya-Kay 셈, 문턱 0.5 의 띠로 끊는다)
float readHairStrand(vec3 tangent, vec3 normal, vec3 halfway, float shift, float exponent) {
	vec3 shiftedTangent = tangent + normal * shift;
	shiftedTangent *= inversesqrt(max(dot(shiftedTangent, shiftedTangent), 1e-12));
	float tangentHalfway = dot(shiftedTangent, halfway);
	float strand = smoothstep(-1.0, 0.0, tangentHalfway) * pow(sqrt(max(1.0 - tangentHalfway * tangentHalfway, 0.0)), exponent);
	return smoothstep(0.5 - hairHighlightSettings.x, 0.5 + hairHighlightSettings.x, strand);
}
ToonSurface readSurface() {
	ToonSurface surface;
#ifdef VANILLA_COLOR_SPACE_LINEAR
	vec3 color = toLinear(surfaceColor) * toLinear(surfaceTint.rgb);
#else
	vec3 color = surfaceColor * surfaceTint.rgb;
#endif
	float opacity = alpha * tintColor.a * surfaceTint.a;
	vec2 uv = surfaceUv * uvTransform.zw + uvTransform.xy;
	if (TOON_USES_BOX_PROJECTION) {
		// 상자 투영: UV 없는 모형을 모형 좌표의 면 노멀이 가장 큰 축의 나머지 두 좌표 x boxProjectionScale 로 읽는다. (유니티 Triplanar, 언리얼 WorldAlignedTexture 와 같은 뜻, 면마다 한 축)
		// 세 축이 비기는 면(팔면체처럼 45 도)은 화면 미분의 오차로 화소마다 축이 갈려 지글거리니, 합의 0.2 %, 0.1 % 를 x, y 에 더해 x, y, z 차례로 고른다.
		vec3 localFace = abs(cross(dFdx(localPosition), dFdy(localPosition)));
		localFace += vec3(0.002, 0.001, 0.0) * (localFace.x + localFace.y + localFace.z);
		vec2 boxUv = localFace.x >= localFace.y && localFace.x >= localFace.z ? localPosition.zy : (localFace.y >= localFace.z ? localPosition.xz : localPosition.xy);
		uv = boxUv * normalSettings.z * uvTransform.zw + uvTransform.xy;
	}
	if (TOON_USES_BASE_TEXTURE) {
		vec4 texel = texture(baseColorTexture, uv);
		color *= texel.rgb;
		opacity *= texel.a;
	}
	vec3 emission = toLinear(emissiveColor.rgb) * emissiveColor.a;
#ifdef VANILLA_COLOR_SPACE_LINEAR
	if (TOON_USES_EMISSIVE_TEXTURE) {
		emission *= texture(emissiveTexture, uv).rgb;
	}
	if (TOON_USES_DECAL_TEXTURE) {
		vec4 decal = texture(decalTexture, surfaceUv * decalUvTransform.zw + decalUvTransform.xy);
		vec3 decalTint = decal.rgb * toLinear(decalColor.rgb);
		color = mix(color, decalTint, decal.a);
		emission += decalTint * decal.a * decalColor.a;
	}
#else
	if (TOON_USES_EMISSIVE_TEXTURE) {
		emission *= toLinear(texture(emissiveTexture, uv).rgb);
	}
	if (TOON_USES_DECAL_TEXTURE) {
		vec4 decal = texture(decalTexture, surfaceUv * decalUvTransform.zw + decalUvTransform.xy);
		vec3 decalTint = decal.rgb * decalColor.rgb;
		color = mix(color, decalTint, decal.a);
		emission += toLinear(decalTint) * decal.a * decalColor.a;
	}
#endif
	surface.baseColor = color;
	surface.alpha = opacity;
	surface.emission = emission + toLinear(surfaceEmissive.rgb) * surfaceEmissive.a;
	surface.normal = normalize(worldNormal);
	if (TOON_USES_HAIR_HIGHLIGHT) {
		// 머리카락 결 접선: 노멀 맵과 같은 화면 미분 틀의 v 쪽(hairTangentAxis \"v\", 기본)이나 u 쪽(\"u\") 접선이다. (정점 꼴 그대로, 붕괴3rd \"Anisotropic lighting using Tangent\")
		// 이동 텍스처의 R 은 텍셀마다 두 겹의 이동에 더할 잡음이다. (0 ~ 1 을 -0.5 ~ 0.5 로)
		mat3 hairFrame = readTangentFrame(surface.normal, uv);
		vec3 strandTangent = hairHighlightSettings.y > 0.5 ? hairFrame[0] : hairFrame[1];
		hairStrandTangent = strandTangent * inversesqrt(max(dot(strandTangent, strandTangent), 1e-12));
		hairShiftNoise = 0.0;
		if (TOON_USES_HAIR_SHIFT_TEXTURE) {
			hairShiftNoise = (texture(controlTexture, uv).r - 0.5) * hairHighlightSettings.z;
		}
	}
	if (TOON_USES_NORMAL_MAP) {
		// 노멀 맵: 접선 틀을 화면 미분으로 셈한다. (readTangentFrame)
		// normalSettings.y(normalScale) 는 맵 노멀의 xy 배다. (glTF normalTexture.scale, 유니티 노멀 맵 세기와 같은 셈)
		// normalSettings.x 가 2 면 두 채널(BC5) 맵이라 xy 에서 z 를 되살린다.
		vec3 mapNormal = texture(normalMapTexture, uv).xyz * 2.0 - 1.0;
		if (normalSettings.x > 1.5) {
			mapNormal.z = sqrt(max(0.0, 1.0 - dot(mapNormal.xy, mapNormal.xy)));
		}
		surface.normal = normalize(readTangentFrame(surface.normal, uv) * vec3(mapNormal.xy * normalSettings.y, mapNormal.z));
	}
	surface.glow = surfaceMaterial.x;
	surface.isUnlit = surfaceMaterial.y > 0.5;
	surface.detail = surfaceDetail;
	surface.uv = surfaceUv;
	surface.uv1 = surfaceUv1;
	surface.localPosition = localPosition;
	surface.worldPosition = worldPosition;
	surface.viewDirection = readViewDirection();
	surface.shadeOffset = shadeOffset;
	surface.specularMask = highlightScale.x;
	surface.rimMask = highlightScale.y;
	surface.matcapMask = 1.0;
	if (TOON_USES_MASK_TEXTURE) {
		// 마스크 텍스처: R 은 하이라이트, G 는 림, B 는 매트캡 세기에 곱한다. A 는 뒤 판을 위해 비워 둔다. (유니티 툰 셰이더의 High Color Mask, Rim Light Mask, MatCap Mask 를 한 장에, UV 는 노멀 맵과 같다)
		vec3 mask = texture(surfaceMaskTexture, uv).rgb;
		surface.specularMask *= mask.r;
		surface.rimMask *= mask.g;
		surface.matcapMask = mask.b;
	}
	if (TOON_USES_SHADE_COLOR_TEXTURE) {
		// 그늘 색 텍스처: 합치기가 해를 받는 몫으로 그늘 쪽 바탕색을 섞는다. (UV 는 노멀 맵과 같다)
#ifdef VANILLA_COLOR_SPACE_LINEAR
		shadeColorTexel = texture(shadeColorTexture, uv).rgb;
#else
		shadeColorTexel = toLinear(texture(shadeColorTexture, uv).rgb);
#endif
	}
	if (TOON_USES_FACE_SHADOW_TEXTURE) {
		// 얼굴 그림자 맵: 해 방향을 머리의 수평면(faceForward, faceRight 가 펼친 면)에 내려 앞에서 얼마나 돌았는지를 텍스처 문턱(R)과 견준다.
		// 텍스처는 빛이 오른쪽(faceRight)에서 올 때를 그린 것이고 해가 왼쪽이면 u 를 뒤집어 읽는다. (하이파이 러시, 명조, 언리얼 툰의 거리장 램프 오프셋)
		vec3 faceForward = faceForwardSettings.xyz;
		vec3 faceRight = faceRightSettings.xyz;
		vec3 faceUp = normalize(cross(faceForward, faceRight));
		vec3 toSun = -normalize(sunDirection);
		vec3 sunFlat = toSun - faceUp * dot(toSun, faceUp);
		sunFlat *= inversesqrt(max(dot(sunFlat, sunFlat), 1e-12));
		float lightAmount = 1.0 - (dot(sunFlat, faceForward) * 0.5 + 0.5);
		vec2 faceUv = dot(sunFlat, faceRight) < 0.0 ? vec2(1.0 - uv.x, uv.y) : uv;
		faceLitAmount = smoothstep(-faceForwardSettings.w, faceForwardSettings.w, texture(faceShadowTexture, faceUv).r - lightAmount);
	}
	return surface;
}
ToonLighting readLighting(ToonSurface surface) {
	ToonLighting lighting;
	vec3 normal = surface.normal;
	vec3 viewDirection = surface.viewDirection;
	float shadow = TOON_USES_SHADOW ? readShadow() : 1.0;
	float specularNormalization = energyNormalized > 0.5 ? (specularLight.y + 8.0) * RECIPROCAL_PI / 8.0 : 1.0;
	bool hasSpecular = TOON_USES_SPECULAR;
	vec3 specularSum = vec3(0.0);
	vec3 sunLightColor = readLimitedDirectionalColor(sunColor);
	vec3 toSun = -normalize(sunDirection);
	float sunCosine = dot(normal, toSun);
	float sunCoordinate = readToonCoordinate(sunCosine, surface.shadeOffset) * shadow;
	float sunLevelCosine = sunCosine * shadow;
	if (TOON_USES_FACE_SHADOW_TEXTURE) {
		// 얼굴 그림자 맵: 해의 램프 자리와 받는 몫을 노멀 대신 얼굴 문턱으로 정한다. (채움빛, 점광, 그림자 맵은 그대로)
		sunCoordinate = faceLitAmount * shadow;
		sunLevelCosine = sunCoordinate;
	}
	vec3 sunRamp = readShadeRamp(sunCoordinate);
	vec2 shadeLevelRange = readShadeLevelRange();
	float sunLevel = readShadeLevelWithRange(sunRamp, sunLevelCosine, shadeLevelRange);
#ifdef TOON_AMBIENT_OCCLUSION
	// 직접 빛의 가림. (1 - 몫 x (1 - 보임), 칸을 고른 뒤 해, 채움빛, 점광의 확산과 반사광에 곱한다, 몫 0 이나 트인 곳은 정확히 1)
	float ambientOcclusion = readAmbientOcclusion();
	float directOcclusion = 1.0 - ambientOcclusionDirectLightingStrength * (1.0 - ambientOcclusion);
#else
	const float directOcclusion = 1.0;
#endif
	vec3 sunLight = sunRamp * directOcclusion * mix(readLightColor(sunLightColor, lightColorUsage.y), readLightColor(sunLightColor, lightColorUsage.x), sunLevel);
#ifdef TOON_AMBIENT_OCCLUSION
	vec3 irradiance = sunLight + mix(groundColor, skyColor, normal.y * 0.5 + 0.5) * ambientOcclusion;
#else
	vec3 irradiance = sunLight + mix(groundColor, skyColor, normal.y * 0.5 + 0.5);
#endif
	if (hasSpecular) {
		specularSum += readLightColor(sunLightColor, lightColorUsage.z) * directOcclusion * readToonSpecular(normal, toSun, viewDirection) * sunLevel;
	}
	vec3 toFill = -normalize(fillDirection);
	float fillCosine = dot(normal, toFill);
	irradiance += readLightColor(readLimitedDirectionalColor(fillColor), lightColorUsage.x) * directOcclusion * readShadeLevelWithRange(readShadeRamp(readToonCoordinate(fillCosine, surface.shadeOffset)), fillCosine, shadeLevelRange);
	// 물체별 빛 목록. (렌더러가 이 그리기의 경계에 반지름이 닿지 않는 점광의 비트를 pointLightCulledMask 에 켜 넘긴다, 그 빛은 어느 화소에서도 아래의 반지름 밖 건너뛰기에 걸려 기여가 0 이라 통째로 건너뛴다)
	// - 비트는 그리기마다 같아 모든 화소가 같은 갈래를 돈다. (도함수가 그대로 정해진다, 값을 올리지 않은 프로그램은 0 이라 모든 빛을 돈다)
	// - 점광이 없는 빛 묶음의 몸은 고리를 통째로 뺀다. (TOON_NO_POINT_LIGHTS, 유니티 URP 의 _ADDITIONAL_LIGHTS 키워드처럼 점광 그림자 샘플러도 빠진다)
#ifndef TOON_NO_POINT_LIGHTS
	int pointLightActiveMask = ~pointLightCulledMask & ((1 << pointLightCount) - 1);
	for (int index = 0; index < 8; ++index) {
		if (index >= pointLightCount) {
			break;
		}
		if ((pointLightActiveMask >> index) == 0) {
			break;
		}
		if (((pointLightActiveMask >> index) & 1) == 0) {
			continue;
		}
		vec3 toLight = pointLightPositions[index].xyz - surface.worldPosition;
		float lightDistance = length(toLight);
		vec3 lightDirection = toLight / max(lightDistance, 0.0001);
		float lightRange = pointLightPositions[index].w;
		vec3 shape = pointLightShapes[index];
		float lightShadow = 1.0;
		int shadowSlot = int(pointLightShadowSlots[index] + 0.5) - 1;
		// 갈래 조건만 따로 건다. (그림자 갈래를 끈 몸에서 셰이더 컴파일러가 상수 조건 갈래를 지워 localShadowTexture 가 활성 샘플러에서 빠진다, 크롬 158 ANGLE 은 && 의 상수를 접지 않아 남았다)
		if (TOON_USES_SHADOW) {
			if (shadowSlot >= 0) {
				lightShadow = readLocalShadow(shadowSlot, surface.worldPosition, normal);
			}
		}
		float cosine = (dot(normal, lightDirection) + shape.z) / (1.0 + shape.z);
		float rampCoordinate = readToonCoordinate(cosine, surface.shadeOffset) * lightShadow;
		// 도함수(fwidth)는 갈래 안에서 셈하면 쿼드 이웃이 건너뛴 화소에서 정해지지 않으니 모든 화소가 함께 도는 여기서 셈한다.
		float rampEdgeWidth = max(fwidth(rampCoordinate), 0.0001);
		float blinn = 0.0;
		float specularEdgeWidth = 1.0;
		if (hasSpecular) {
			blinn = pow(max(dot(normal, normalize(lightDirection + viewDirection)), 0.0), specularLight.y);
			specularEdgeWidth = max(fwidth(blinn), 0.0001);
		}
		// 반지름 밖(window 가 정확히 0)이면 이 빛의 기여가 0 이라 도함수 없는 무거운 셈을 건너뛴다.
		if (TOON_USES_POINT_RANGE && shape.y > 0.0 && lightDistance >= lightRange) {
			continue;
		}
		float window = 1.0;
		if (TOON_USES_POINT_RANGE) {
			window = clamp(1.0 - pow(lightDistance / lightRange, shape.y), 0.0, 1.0);
			window *= window;
		}
		float falloff = TOON_USES_POINT_DECAY ? window / max(pow(lightDistance, shape.x), 0.01) : window;
		vec4 spot = pointLightSpots[index];
		if (TOON_USES_POINT_SPOT) {
			vec2 cone = pointLightCones[index];
			float angular = clamp(dot(spot.xyz, -lightDirection) * cone.x + cone.y, 0.0, 1.0);
			falloff *= angular * angular;
		}
		float level = readShadeLevelWithRange(readShadeRampWithWidth(rampCoordinate, rampEdgeWidth), cosine * lightShadow, shadeLevelRange);
		vec3 pointColor = readLimitedLocalColor(pointLightColors[index] * falloff);
		irradiance += readLightColor(pointColor, lightColorUsage.x) * directOcclusion * level;
		if (hasSpecular) {
			specularSum += readLightColor(pointColor, lightColorUsage.z) * directOcclusion * readToonSpecularWithWidth(blinn, specularEdgeWidth) * level;
		}
	}
#endif
	lighting.irradiance = irradiance;
	lighting.specular = hasSpecular ? specularSum * specularColor * specularLight.x * specularNormalization : vec3(0.0);
	if (TOON_USES_HAIR_HIGHLIGHT) {
		// 머리카락 이방성 하이라이트: 두 겹(색, 지수, 이동)을 해의 받는 몫과 해 빛색에 곱해 반사광에 더한다. (합치기에서 specularMask, 마스크 텍스처 R 이 곱해짐)
		// 에너지 보존 셈이면 확산과 같은 1/π 를 곱해 해 세기에 대한 띠 밝기를 맞춘다.
		vec3 hairHalfway = normalize(toSun + viewDirection);
		vec3 hairPrimary = toLinear(hairHighlightColor.rgb) * (hairHighlightColor.w * readHairStrand(hairStrandTangent, normal, hairHalfway, hairHighlightShape.y + hairShiftNoise, hairHighlightShape.x));
		vec3 hairSecondary = toLinear(hairHighlightSecondaryColor.rgb) * (hairHighlightSecondaryColor.w * readHairStrand(hairStrandTangent, normal, hairHalfway, hairHighlightShape.w + hairShiftNoise, hairHighlightShape.z));
		float hairEnergyScale = energyNormalized > 0.5 ? RECIPROCAL_PI : 1.0;
		lighting.specular += (hairPrimary + hairSecondary) * readLightColor(sunLightColor, lightColorUsage.z) * directOcclusion * sunLevel * hairEnergyScale;
	}
	lighting.rim = vec3(0.0);
	if (TOON_USES_RIM) {
		float rimTerm = pow(1.0 - clamp(dot(normal, viewDirection), 0.0, 1.0), rimLight.a);
		float edgeWidth = max(fwidth(rimTerm), 0.0001);
		float rim = mix(smoothstep(0.5 - edgeWidth, 0.5 + edgeWidth, rimTerm), rimTerm, rimShape.x);
		lighting.rim = rimLight.rgb * mix(vec3(1.0), sunLightColor, lightColorUsage.w) * rim * mix(1.0, sunLevel, rimShape.y);
	}
	if (TOON_USES_SHADE_RIM) {
		float shadeRimTerm = pow(1.0 - clamp(dot(normal, viewDirection), 0.0, 1.0), shadeRimLight.a);
		float edgeWidth = max(fwidth(shadeRimTerm), 0.0001);
		float shadeRim = mix(smoothstep(0.5 - edgeWidth, 0.5 + edgeWidth, shadeRimTerm), shadeRimTerm, rimShape.x);
		lighting.rim += shadeRimLight.rgb * mix(vec3(1.0), sunLightColor, lightColorUsageExtra.x) * clamp(shadeRim - (sunCosine * 0.5 + 0.5), 0.0, 1.0);
	}
	lighting.shadow = shadow;
	lighting.sunLevel = sunLevel;
	return lighting;
}
void main() {
	ToonSurface surface = readSurface();
	applySurface(surface);
	// 알파 시험. (alphaCutoff 를 준 그리기의 몸만 버리기 문을 가진다, 그 밖은 TOON_NO_ALPHA_TEST 로 문이 없어 이른 깊이 시험이 그대로 걸린다, 유니티 URP 의 _ALPHATEST_ON 변형)
#ifndef TOON_NO_ALPHA_TEST
	if (alphaCutoff > 0.0 && surface.alpha < alphaCutoff) {
		discard;
	}
#endif
#ifdef VANILLA_COLOR_SPACE_LINEAR
	vec3 tintLinear = toLinear(tintColor.rgb);
	vec3 albedo = tintAmount < 0.0 ? surface.baseColor * tintLinear : mix(surface.baseColor, tintLinear, tintAmount);
#else
	vec3 tintedColor = tintAmount < 0.0 ? surface.baseColor * tintColor.rgb : mix(surface.baseColor, tintColor.rgb, tintAmount);
	vec3 albedo = toLinear(tintedColor);
#endif
	vec3 emission = surface.emission + albedo * surface.glow * glowScale;
	vec3 color;
	if (surface.isUnlit) {
		color = albedo + emission;
	}
	else {
		ToonLighting lighting = readLighting(surface);
		applyLight(surface, lighting);
		if (TOON_USES_SHADE_COLOR_TEXTURE) {
			// 그늘 색 텍스처: 그늘 쪽 바탕색을 multiply 면 바탕색 x 텍셀, replace 면 텍셀로 두고 해를 받는 몫으로 섞는다. (유니티 툰 셰이더 Shade Map, 길티기어 Xrd 틴트 텍스처, lilToon 그늘 색 텍스처)
			// mix(그늘, 바탕, 몫) 과 같은 값을 바탕 쪽에서 섞어 몫이 1 인 밝은 면은 바탕색 그대로다.
			vec3 shadeAlbedo = surfaceSettings.w > 0.5 ? shadeColorTexel : albedo * shadeColorTexel;
			albedo = mix(albedo, shadeAlbedo, 1.0 - lighting.sunLevel);
		}
		float diffuseScale = energyNormalized > 0.5 ? RECIPROCAL_PI : 1.0;
		// 밝기 바닥: 확산 몫을 바탕색 x minimumBrightness 아래로 내리지 않는다. (lilToon 의 明るさの下限, 유니티 툰 셰이더의 최소 밝기와 같은 뜻, 0 이면 그대로)
		color = max(albedo * lighting.irradiance * diffuseScale, albedo * surfaceSettings.y) + lighting.specular * surface.specularMask + lighting.rim * surface.rimMask + emission;
	}
	// 보기 노멀과 해 빛색은 매캡과 천사 고리가 켜진 때만 쓰니 그 갈래 안에서 셈한다. (끄면 모든 화소가 셈하던 노멀 정규화와 빛 제한을 건너뜀, 값은 같다)
	if (TOON_USES_MATCAP) {
		vec3 viewNormal = normalize(viewRotation * surface.normal);
		vec3 sunLightColor = readLimitedDirectionalColor(sunColor);
#ifdef VANILLA_COLOR_SPACE_LINEAR
		vec3 matcap = texture(matcapTexture, vec2(viewNormal.x * 0.5 + 0.5, 0.5 - viewNormal.y * 0.5)).rgb * mix(vec3(1.0), sunLightColor, lightColorUsageExtra.y);
#else
		vec3 matcap = toLinear(texture(matcapTexture, vec2(viewNormal.x * 0.5 + 0.5, 0.5 - viewNormal.y * 0.5)).rgb) * mix(vec3(1.0), sunLightColor, lightColorUsageExtra.y);
#endif
		float matcapAmount = matcapSettings.y * surface.matcapMask;
		color = matcapSettings.z > 0.5 ? color + matcap * matcapAmount : color * mix(vec3(1.0), matcap, matcapAmount);
	}
	if (TOON_USES_ANGEL_RING) {
		vec3 viewNormal = normalize(viewRotation * surface.normal);
		vec3 sunLightColor = readLimitedDirectionalColor(sunColor);
		vec2 ringOffset = mix(viewNormal, vec3(0.0, 0.0, 1.0), angelRingSettings.y).xy * 0.5;
		vec2 ringNormal = vec2(ringOffset.x * cameraRoll.x + ringOffset.y * cameraRoll.y, ringOffset.y * cameraRoll.x - ringOffset.x * cameraRoll.y) + 0.5;
		vec2 ringUv = vec2(ringNormal.x, 1.0 - mix(1.0 - surface.uv1.y, ringNormal.y, angelRingSettings.z));
		vec4 ring = texture(angelRingTexture, ringUv);
#ifdef VANILLA_COLOR_SPACE_LINEAR
		vec3 ringColor = ring.rgb * angelRingColor * mix(vec3(1.0), sunLightColor, lightColorUsageExtra.z);
#else
		vec3 ringColor = toLinear(ring.rgb) * angelRingColor * mix(vec3(1.0), sunLightColor, lightColorUsageExtra.z);
#endif
		color = angelRingSettings.w > 0.5 ? color * (1.0 - ring.a) + ringColor * ring.a : color + ringColor;
	}
	float opacity = surface.alpha;
	if (softEdge > 0.0) {
		opacity *= pow(abs(dot(surface.normal, surface.viewDirection)), softEdge);
	}
	vec3 outputColor = toOutput(color * colorScale);
	if (premultipliedOutput > 0.5) {
		outputColor *= opacity;
	}
	fragmentColor = vec4(outputColor, opacity);
}
";

/// 바깥선 껍데기를 그리는 셰이더. (껍데기는 뒷면만 그려 몸 둘레에 테로 보인다)
const OUTLINE_VERTEX_BODY: &str = "layout(std140) uniform ToonDrawOutline {
	vec4 outlineColor;
	vec3 outlineLightColor;
	float outlineWidthScale;
	float outlineOffsetZ;
	float alpha;
	float premultipliedOutput;
};
out float outlineTint;
void main() {
	ToonVertex vertex = readVertex();
	applyVertex(vertex);
	mat4 objectMatrix = vertex.modelMatrix * readSkinMatrix();
	vec3 basePosition = (objectMatrix * vec4(vertex.localPosition, 1.0)).xyz;
	vec3 offset = mat3(objectMatrix) * vertex.localNormal;
	float scale = outlineWidthScale;
	if (outlineDistanceScale.x > 0.0 && cameraPosition.w > 0.5) {
		scale *= clamp(distance(cameraPosition.xyz, basePosition) / outlineDistanceScale.x, outlineDistanceScale.y, outlineDistanceScale.z);
	}
	if (outlineFadeDistance.y > outlineFadeDistance.x && cameraPosition.w > 0.5) {
		scale *= smoothstep(outlineFadeDistance.y, outlineFadeDistance.x, distance(cameraPosition.xyz, vertex.modelMatrix[3].xyz));
	}
	vec3 position = basePosition + offset * scale;
	vec3 awayFromCamera = cameraPosition.w > 0.5 ? normalize(position - cameraPosition.xyz) : cameraForward;
	outlineTint = vertex.tint.a;
	gl_Position = viewProjectionMatrix * vec4(position + awayFromCamera * outlineOffsetZ, 1.0);
}
";

const OUTLINE_FRAGMENT_SHADER: &str = concat!("#version 300 es
precision highp float;
", frame_block_chunk!(), "in float outlineTint;
layout(std140) uniform ToonDrawOutline {
	vec4 outlineColor;
	vec3 outlineLightColor;
	float outlineWidthScale;
	float outlineOffsetZ;
	float alpha;
	float premultipliedOutput;
};
out vec4 fragmentColor;
#ifdef VANILLA_COLOR_SPACE_LINEAR
vec3 toLinear(vec3 color) {
	vec3 value = max(color, vec3(0.0));
	return mix(value / 12.92, pow((value + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), value));
}
#endif
void main() {
#ifdef VANILLA_COLOR_SPACE_LINEAR
	vec3 color = (hdrOutput > 0.5 ? toLinear(outlineColor.rgb) : outlineColor.rgb) * outlineLightColor;
#else
	vec3 color = (hdrOutput > 0.5 ? pow(outlineColor.rgb, vec3(2.2)) : outlineColor.rgb) * outlineLightColor;
#endif
	float outputAlpha = outlineColor.a * alpha * outlineTint;
	if (premultipliedOutput > 0.5) {
		color *= outputAlpha;
	}
	fragmentColor = vec4(color, outputAlpha);
}
");

/// 바깥선 갈래의 바깥선 셰이더 글. (원본 TOON_OUTLINE_VERTEX_GLSL_TABLE 과 TOON_OUTLINE_FRAGMENT_GLSL_TABLE, 켠 갈래만 OUTLINE_VERTEX_BODY 와 OUTLINE_FRAGMENT_SHADER 의 닻 글을 바꿔 넣는다, 끈 바깥선은 글이 그대로다, insert_outline_features)
/// - (이름, 닻 글, 바꿀 글) 의 차례대로 바꾼다. (몸의 더하는 갈래와 같은 꼴, 원본 표와 같은 차례와 글자)
///   outlineBlock 은 갈래가 하나라도 켜지면 블록에 칸 셋을 더한다. outlineSurfaceUv 는 색 텍스처나 바탕색 섞기가, outlineLineColor 는 그 둘이 켜지면 같이 들어간다.
/// - 블록에 더하는 칸: outlineSettings (x 꼭짓점 깊이 밀기 배, y 바탕색 섞기 몫, z 섞기 꼴 0 곱하기 1 바꾸기, w 바탕색 배), outlineUvTransform (몸의 uvTransform), outlineBaseTint (그리기 틴트 rgb, w tintAmount, 0 보다 작으면 곱하기)
/// - outlineVertexDepth 꼭짓점 깊이 밀기: 껍데기 점마다의 깊이 밀기(vertexMaterial 의 x, MeshBuilder 의 outline_depth_data) x outlineSettings.x 를 outlineOffsetZ 에 더해 카메라에서 먼 쪽으로 민다.
///   안쪽 선이 몸 뒤로 묻혀 바깥 윤곽만 남는다. CEDEC 2024 (<https://game.watch.impress.co.jp/docs/kikaku/1617901.html>) "アウトライン用の頂点を奥にずらすことで、一番外側の輪郭だけが残って見える"
///   lilToon Z Bias (<https://lilxyzw.github.io/lilToon/ja_JP/outline/outline.html>)
/// - outlineWidthTexture 굵기 텍스처: 정점 셰이더가 textureLod 로 R 을 읽어 굵기 배에 곱한다. (0 이면 그 점의 선이 없다)
///   유니티 툰 셰이더 Outline Width Map (<https://docs.unity3d.com/Packages/com.unity.toonshader@0.16/manual/Outline.html>) "Outline Width Map" 그레이스케일
/// - outlineColorTexture 색 텍스처, outlineBaseColor 바탕색 섞기: 선형 색 공간은 선형 값, 감마 색 공간은 sRGB 값으로 셈한다. (몸의 바탕색과 같은 공간)
///   바탕 = 껍데기 점의 꼭짓점 색 x 인스턴스 틴트 x 바탕색 텍스처, 그리기 틴트는 몸처럼 곱하거나(tint_amount 없음) 섞는다.
///   곱하기는 선 색 x mix(1, 바탕, 몫), 바꾸기는 mix(선 색, 바탕 x 배, 몫)이다. 색 텍스처는 그 뒤 rgb 를 곱한다. 해 빛색 곱은 그대로다.
///   유니티 툰 셰이더 (위 주소) "Outline color can be set directly or blended with the character's base colors.", lilToon (위 주소) "テクスチャから色を取得することで色トレスのような表現もできます"
/// - dissolve 디졸브: 몸과 같은 디졸브 값(toondissolve.rs)으로 녹은 자리의 선을 버리고, 비치는 그리기는 선의 불투명도에 남김을 곱한다.
/// - uvMotion 텍스처 좌표의 움직임: 굵기 텍스처는 정점 셰이더가, 색과 바탕 텍스처는 조각 셰이더가 몸과 같은 움직임을 건 좌표로 읽는다. (toonuvmotion.rs, outlineWidthUvMotion, outlineSurfaceUvMotion 들은 켠 텍스처에 맞춰 insert_outline_features 가 고른다)
const TOON_OUTLINE_BLOCK_FIELDS_GLSL: &str = "\tfloat premultipliedOutput;\n\t// 바깥선 갈래 칸. (x 꼭짓점 깊이 밀기 배, y 바탕색 섞기 몫, z 섞기 꼴 0 곱하기 1 바꾸기, w 바탕색 배)\n\tvec4 outlineSettings;\n\t// 텍스처 좌표 옮김. (몸의 uvTransform)\n\tvec4 outlineUvTransform;\n\t// 그리기 틴트. (rgb sRGB, w tintAmount, 0 보다 작으면 곱하기)\n\tvec4 outlineBaseTint;\n};\n";
/// 디졸브의 정점 셰이더 글. (원본 TOON_DISSOLVE_VERTEX_GLSL, 네 정점 셰이더(몸, 바깥선, 그림자 깊이, 알파 시험 그림자 깊이)의 main 첫 줄이 닻이다)
pub(crate) const TOON_DISSOLVE_VERTEX_GLSL: (&str, &str, &str) = ("dissolve", "void main() {\n\tToonVertex vertex = readVertex();\n", concat!(dissolve_vertex_head_glsl_source!(), "void main() {\n\tToonVertex vertex = readVertex();\n", dissolve_vertex_body_glsl_source!()));
const TOON_OUTLINE_VERTEX_GLSL_TABLE: [(&str, &str, &str); 12] = [
	("outlineBlock", "\tfloat premultipliedOutput;\n};\n", TOON_OUTLINE_BLOCK_FIELDS_GLSL),
	("outlineWidthTexture", "out float outlineTint;\n", "out float outlineTint;\n// 바깥선 굵기 텍스처. (R 을 굵기 배에 곱한다)\nuniform sampler2D outlineWidthTexture;\n"),
	("outlineSurfaceUv", "out float outlineTint;\n", "out float outlineTint;\n// 껍데기 점의 텍스처 좌표. (outlineUvTransform 을 건 것)\nout vec2 outlineUv;\n"),
	("outlineBaseColor", "out float outlineTint;\n", "out float outlineTint;\n// 껍데기 점의 꼭짓점 색과 인스턴스 틴트. (sRGB)\nout vec3 outlineSurfaceColor;\nout vec3 outlineSurfaceTint;\n"),
	("outlineWidthTexture", "\tvec3 position = basePosition + offset * scale;\n", "\tscale *= textureLod(outlineWidthTexture, vertex.uv * outlineUvTransform.zw + outlineUvTransform.xy, 0.0).r;\n\tvec3 position = basePosition + offset * scale;\n"),
	("outlineSurfaceUv", "\toutlineTint = vertex.tint.a;\n", "\toutlineTint = vertex.tint.a;\n\toutlineUv = vertex.uv * outlineUvTransform.zw + outlineUvTransform.xy;\n"),
	("outlineBaseColor", "\toutlineTint = vertex.tint.a;\n", "\toutlineTint = vertex.tint.a;\n\toutlineSurfaceColor = vertex.color;\n\toutlineSurfaceTint = vertex.tint.rgb;\n"),
	("outlineVertexDepth", "\tgl_Position = viewProjectionMatrix * vec4(position + awayFromCamera * outlineOffsetZ, 1.0);\n", "\tgl_Position = viewProjectionMatrix * vec4(position + awayFromCamera * (outlineOffsetZ + vertex.material.x * outlineSettings.x), 1.0);\n"),
	TOON_DISSOLVE_VERTEX_GLSL,
	("outlineWidthUvMotion", "out float outlineTint;\n", concat!("out float outlineTint;\n", uv_motion_vertex_glsl_source!())),
	("outlineWidthUvMotion", "textureLod(outlineWidthTexture, vertex.uv * outlineUvTransform.zw + outlineUvTransform.xy, 0.0)", "textureLod(outlineWidthTexture, applyUvMotion(vertex.uv * outlineUvTransform.zw, outlineUvTransform.xy), 0.0)"),
	("outlineSurfaceUvMotion", "\toutlineUv = vertex.uv * outlineUvTransform.zw + outlineUvTransform.xy;\n", "\toutlineUv = vertex.uv * outlineUvTransform.zw;\n"),
];

/// 바깥선 갈래의 바깥선 조각 셰이더 글. (TOON_OUTLINE_VERTEX_GLSL_TABLE 의 설명)
const TOON_OUTLINE_FRAGMENT_GLSL_TABLE: [(&str, &str, &str); 15] = [
	("outlineBlock", "\tfloat premultipliedOutput;\n};\n", TOON_OUTLINE_BLOCK_FIELDS_GLSL),
	("outlineSurfaceUv", "in float outlineTint;\n", "in float outlineTint;\nin vec2 outlineUv;\n"),
	("outlineBaseColor", "in float outlineTint;\n", "in float outlineTint;\nin vec3 outlineSurfaceColor;\nin vec3 outlineSurfaceTint;\n"),
	("outlineColorTexture", "out vec4 fragmentColor;\n", "out vec4 fragmentColor;\n// 바깥선 색 텍스처. (색 자료, rgb 를 선 색에 곱한다)\nuniform sampler2D outlineColorTexture;\n"),
	("outlineBaseColor", "out vec4 fragmentColor;\n", "out vec4 fragmentColor;\n// 몸의 바탕색 텍스처. (몸과 같은 유닛, 주지 않은 그리기는 흰 텍스처)\nuniform sampler2D baseColorTexture;\n"),
	("outlineLineColor", "void main() {\n", "#ifdef VANILLA_COLOR_SPACE_LINEAR\nvec3 toSrgb(vec3 color) {\n\tvec3 value = clamp(color, 0.0, 1.0);\n\treturn mix(value * 12.92, 1.055 * pow(value, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), value));\n}\n#endif\n// 선 색 읽기. (선형 색 공간은 선형 값, 감마 색 공간은 sRGB 값)\nvec3 readOutlineLineColor() {\n#ifdef VANILLA_COLOR_SPACE_LINEAR\n\tvec3 lineColor = toLinear(outlineColor.rgb);\n#else\n\tvec3 lineColor = outlineColor.rgb;\n#endif\n\treturn lineColor;\n}\nvoid main() {\n"),
	("outlineBaseColor", "\treturn lineColor;\n", "\tvec3 baseTexel = texture(baseColorTexture, outlineUv).rgb;\n#ifdef VANILLA_COLOR_SPACE_LINEAR\n\tvec3 baseColor = toLinear(outlineSurfaceColor) * toLinear(outlineSurfaceTint) * baseTexel;\n\tvec3 baseTint = toLinear(outlineBaseTint.rgb);\n#else\n\tvec3 baseColor = outlineSurfaceColor * outlineSurfaceTint * baseTexel;\n\tvec3 baseTint = outlineBaseTint.rgb;\n#endif\n\tbaseColor = outlineBaseTint.w < 0.0 ? baseColor * baseTint : mix(baseColor, baseTint, outlineBaseTint.w);\n\tlineColor = outlineSettings.z > 0.5 ? mix(lineColor, baseColor * outlineSettings.w, outlineSettings.y) : lineColor * mix(vec3(1.0), baseColor, outlineSettings.y);\n\treturn lineColor;\n"),
	("outlineColorTexture", "\treturn lineColor;\n", "\tlineColor *= texture(outlineColorTexture, outlineUv).rgb;\n\treturn lineColor;\n"),
	("outlineLineColor", "#ifdef VANILLA_COLOR_SPACE_LINEAR\n\tvec3 color = (hdrOutput > 0.5 ? toLinear(outlineColor.rgb) : outlineColor.rgb) * outlineLightColor;\n#else\n\tvec3 color = (hdrOutput > 0.5 ? pow(outlineColor.rgb, vec3(2.2)) : outlineColor.rgb) * outlineLightColor;\n#endif\n", "\tvec3 lineColor = readOutlineLineColor();\n#ifdef VANILLA_COLOR_SPACE_LINEAR\n\tvec3 color = (hdrOutput > 0.5 ? lineColor : toSrgb(lineColor)) * outlineLightColor;\n#else\n\tvec3 color = (hdrOutput > 0.5 ? pow(lineColor, vec3(2.2)) : lineColor) * outlineLightColor;\n#endif\n"),
	("dissolve", "void main() {\n", concat!(dissolve_sampler_glsl_source!(), dissolve_fragment_glsl_source!(), "void main() {\n\t// 디졸브: 몸이 녹은 자리의 선을 버린다. (비치는 그리기는 남김을 선의 불투명도에 곱한다)\n\tfloat dissolveOpacity = applyDissolve(readDissolveValue());\n")),
	("dissolve", "\tfloat outputAlpha = outlineColor.a * alpha * outlineTint;\n", "\tfloat outputAlpha = outlineColor.a * alpha * outlineTint * dissolveOpacity;\n"),
	("outlineSurfaceUvMotion", "in vec2 outlineUv;\n", concat!("in vec2 outlineUv;\n", uv_motion_glsl_source!())),
	("outlineSurfaceUvMotion", "vec3 readOutlineLineColor() {\n", "vec3 readOutlineLineColor() {\n\tvec2 movedOutlineUv = applyUvMotion(outlineUv, outlineUvTransform.xy);\n"),
	("outlineBaseUvMotion", "texture(baseColorTexture, outlineUv)", "texture(baseColorTexture, movedOutlineUv)"),
	("outlineColorUvMotion", "texture(outlineColorTexture, outlineUv)", "texture(outlineColorTexture, movedOutlineUv)"),
];

/// 그림자 깊이 갈래의 셰이더 글. (원본 TOON_DEPTH_VERTEX_GLSL_TABLE 과 TOON_DEPTH_FRAGMENT_GLSL_TABLE, 켠 갈래만 그림자 깊이와 알파 시험 그림자 깊이의 정점, 조각 셰이더에 넣는다, 끈 깊이는 글이 그대로다)
/// - dissolve 디졸브: 몸과 같은 디졸브 값(toondissolve.rs)으로 녹은 자리를 버려 그림자도 같이 녹는다. (알파 시험과 같이 켜면 둘 가운데 하나라도 걸린 화소를 버린다)
/// - uvMotion 텍스처 좌표의 움직임: 알파 시험이 몸과 같은 자리의 바탕 텍스처를 읽는다. (toonuvmotion.rs, 알파 시험이 없는 그림자 깊이는 텍스처를 읽지 않아 글이 그대로다)
const TOON_DEPTH_VERTEX_GLSL_TABLE: [(&str, &str, &str); 1] = [TOON_DISSOLVE_VERTEX_GLSL];
const TOON_DEPTH_FRAGMENT_GLSL_TABLE: [(&str, &str, &str); 3] = [
	("dissolve", "void main() {\n", concat!(dissolve_sampler_glsl_source!(), dissolve_fragment_glsl_source!(), "void main() {\n\tapplyDissolve(readDissolveValue());\n")),
	("uvMotion", "uniform sampler2D baseColorTexture;\n", concat!("uniform sampler2D baseColorTexture;\n", uv_motion_glsl_source!())),
	("uvMotion", "\t\tvec2 uv = surfaceUv * uvTransform.zw + uvTransform.xy;\n", "\t\tvec2 uv = applyUvMotion(surfaceUv * uvTransform.zw, uvTransform.xy);\n"),
];

/// 가짜 그림자의 셰이더 글. (원본 FAKE_SHADOW_ 상수들, 그림자 깊이와 알파 시험 그림자 깊이의 정점, 조각 셰이더에 넣어 짓는다, 그림자 깊이의 글은 그대로다, compose_depth_overlay_sources)
/// - 정점은 월드 자리를 fakeShadowShift 만큼 옮기고, 조각은 버리지 않은 화소에 fakeShadowColor 를 낸다. (섞기가 바탕색에 곱한다)
///   모프, 뼈대, 머티리얼 정점 조각, 디졸브, 알파 시험, LOD 교차 페이드 디더는 그림자 깊이와 같은 글이라 같은 자리에서 움직이고 버린다.
/// - lilToon FakeShadow (<https://lilxyzw.github.io/lilToon/ja_JP/advanced/fakeshadow.html>) "メッシュをライトの反対方向にずらして表示することで擬似的な影を生成"
const FAKE_SHADOW_POSITION_ANCHOR: &str = "\tgl_Position = viewProjectionMatrix * vertex.modelMatrix * readSkinMatrix() * vec4(vertex.localPosition, 1.0);\n";
const FAKE_SHADOW_POSITION_GLSL: &str = "\t// 해가 나아가는 쪽으로 민 자리.\n\tvec4 fakeShadowPosition = vertex.modelMatrix * readSkinMatrix() * vec4(vertex.localPosition, 1.0);\n\tfakeShadowPosition.xyz += fakeShadowShift;\n\tgl_Position = viewProjectionMatrix * fakeShadowPosition;\n";
const FAKE_SHADOW_FRAGMENT_ANCHOR: &str = "precision highp float;\n";
const FAKE_SHADOW_FRAGMENT_HEAD_GLSL: &str = concat!("precision highp float;\n", frame_block_chunk!(), "uniform vec3 fakeShadowColor;
out vec4 fragmentColor;
#ifdef VANILLA_COLOR_SPACE_LINEAR
vec3 toLinear(vec3 color) {
	vec3 value = max(color, vec3(0.0));
	return mix(value / 12.92, pow((value + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), value));
}
#endif
");
const FAKE_SHADOW_FRAGMENT_END_GLSL: &str = "	// 바탕색에 곱할 색. (선형 색을 담는 판이면 선형으로)
#ifdef VANILLA_COLOR_SPACE_LINEAR
	fragmentColor = vec4(hdrOutput > 0.5 ? toLinear(fakeShadowColor) : fakeShadowColor, 1.0);
#else
	fragmentColor = vec4(hdrOutput > 0.5 ? pow(fakeShadowColor, vec3(2.2)) : fakeShadowColor, 1.0);
#endif
}
";

/// 화면 공간 앞머리 그림자의 셰이더 글. (원본 HAIR_SHADOW_ 상수들, 받는 모형을 한 번 더 그린다, 가짜 그림자처럼 그림자 깊이와 알파 시험 그림자 깊이의 글에 넣어 짓는다, compose_depth_overlay_sources)
/// - 정점은 몸과 같은 차례로 곱한다. (몸이 쓴 깊이와 LEQUAL 로 견준다, 셰이더가 달라 끝자리가 다를 수 있어 그릴 때 깊이를 조금 당긴다)
/// - 조각은 이 화소에서 그림자가 밀리는 쪽의 반대로 간 자리의 머리카락 깊이를 다섯 번 견준다. 머리카락이 이 면보다 앞이면 그늘이다. 하드웨어 비교 거르기로 읽어 한 화소 안에서도 부드럽다.
///   다섯 탭은 가운데와, 퍼짐 거리에서 (1, 0.5) 를 90 도씩 돌린 넷이다. 가로로도 세로로도 다섯 자리에 고르게 놓여 가장자리가 다섯 단으로 옅어진다.
const HAIR_SHADOW_POSITION_GLSL: &str = "\t// 몸과 같은 차례로 곱한 자리.\n\tvec4 hairShadowPosition = vertex.modelMatrix * readSkinMatrix() * vec4(vertex.localPosition, 1.0);\n\tgl_Position = viewProjectionMatrix * hairShadowPosition;\n";
const HAIR_SHADOW_FRAGMENT_HEAD_GLSL: &str = concat!("precision highp float;\nprecision highp sampler2DShadow;\n", frame_block_chunk!(), "uniform vec3 hairShadowColor;
uniform vec4 hairShadowRect;
uniform vec3 hairShadowOffset;
uniform sampler2DShadow hairDepthTexture;
out vec4 fragmentColor;
#ifdef VANILLA_COLOR_SPACE_LINEAR
vec3 toLinear(vec3 color) {
	vec3 value = max(color, vec3(0.0));
	return mix(value / 12.92, pow((value + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), value));
}
#endif
");
const HAIR_SHADOW_FRAGMENT_END_GLSL: &str = "	// 그림자가 밀리기 앞의 자리에서 머리카락이 이 면보다 앞인 몫.
	vec2 hairPixel = gl_FragCoord.xy - hairShadowRect.xy - hairShadowOffset.xy;
	vec2 tap = vec2(1.0, 0.5) * hairShadowOffset.z;
	float lit = textureLod(hairDepthTexture, vec3(hairPixel * hairShadowRect.zw, gl_FragCoord.z), 0.0);
	for (int index = 0; index < 4; ++index) {
		lit += textureLod(hairDepthTexture, vec3((hairPixel + tap) * hairShadowRect.zw, gl_FragCoord.z), 0.0);
		tap = vec2(-tap.y, tap.x);
	}
	// 바탕색에 곱할 색. (선형 색을 담는 판이면 선형으로)
#ifdef VANILLA_COLOR_SPACE_LINEAR
	vec3 shadowColor = hdrOutput > 0.5 ? toLinear(hairShadowColor) : hairShadowColor;
#else
	vec3 shadowColor = hdrOutput > 0.5 ? pow(hairShadowColor, vec3(2.2)) : hairShadowColor;
#endif
	fragmentColor = vec4(mix(shadowColor, vec3(1.0), lit * 0.2), 1.0);
}
";

/// 그림자 깊이를 그리는 셰이더.
pub(crate) const DEPTH_VERTEX_BODY: &str = "void main() {
	ToonVertex vertex = readVertex();
	applyVertex(vertex);
	gl_Position = viewProjectionMatrix * vertex.modelMatrix * readSkinMatrix() * vec4(vertex.localPosition, 1.0);
}
";

pub(crate) const DEPTH_FRAGMENT_SHADER: &str = "#version 300 es
precision highp float;
void main() {
}
";

/// 알파 시험(alpha_cutoff > 0) 그리기의 그림자 깊이 셰이더. (유니티 URP ShadowCaster 의 _ALPHATEST_ON 변형 꼴, 렌더러가 그런 그리기를 처음 만날 때 짓는다, 원본 DEPTH_ALPHA_TEST_VERTEX_BODY)
/// - 몸 조각 셰이더의 readSurface 와 같은 불투명도(alpha x 틴트 알파 x 정점과 인스턴스 틴트 알파 x 바탕 텍스처 알파, 상자 투영이면 상자 UV)를 alphaCutoff 로 버린다.
/// - 머티리얼 표면 조각(applySurface)이 바꾼 알파는 들지 않는다. (조각은 몸의 표면 구조 전부를 읽어 그림자 깊이에서 돌리지 않는다)
const DEPTH_ALPHA_TEST_VERTEX_BODY: &str = "out vec3 localPosition;
out vec2 surfaceUv;
out float surfaceTintAlpha;
void main() {
	ToonVertex vertex = readVertex();
	applyVertex(vertex);
	localPosition = vertex.localPosition;
	surfaceUv = vertex.uv;
	surfaceTintAlpha = vertex.tint.a;
	gl_Position = viewProjectionMatrix * vertex.modelMatrix * readSkinMatrix() * vec4(vertex.localPosition, 1.0);
}
";

const DEPTH_ALPHA_TEST_FRAGMENT_SHADER: &str = concat!("#version 300 es
precision highp float;
in vec3 localPosition;
in vec2 surfaceUv;
in float surfaceTintAlpha;
", material_block_chunk!(), "uniform sampler2D baseColorTexture;
void main() {
	float opacity = alpha * tintColor.a * surfaceTintAlpha;
	if (textureEnabled.x > 0.5) {
		vec2 uv = surfaceUv * uvTransform.zw + uvTransform.xy;
		if (normalSettings.z > 0.0) {
			vec3 localFace = abs(cross(dFdx(localPosition), dFdy(localPosition)));
			localFace += vec3(0.002, 0.001, 0.0) * (localFace.x + localFace.y + localFace.z);
			vec2 boxUv = localFace.x >= localFace.y && localFace.x >= localFace.z ? localPosition.zy : (localFace.y >= localFace.z ? localPosition.xz : localPosition.xy);
			uv = boxUv * normalSettings.z * uvTransform.zw + uvTransform.xy;
		}
		opacity *= texture(baseColorTexture, uv).a;
	}
	if (opacity < alphaCutoff) {
		discard;
	}
}
");

/// LOD 교차 페이드 디더. (원본 TOON_LOD_FADE_GLSL 과 글자까지 같다, TOON_DRAW_FEATURE_LOD_FADE 프로그램 칸의 조각 셰이더 넷이 main 의 맨 끝에서 부른다, LodGroup 머리말)
/// - 화면 화소의 4x4 순서 디더(바이어 행렬) 문턱 (번호 + 0.5) / 16 을 그리기마다의 lodFade 와 견주어 버린다.
///   lodFade 가 0 이상이면 문턱이 lodFade 이상인 화소를, 음수면 문턱이 -lodFade 보다 작은 화소를 버린다. x 와 -x 는 서로 엇갈린 화소를 남긴다. (유니티 unity_LODFade.x 꼴)
/// - 바이어 번호: a = x ^ y 일 때 ((a & 1) << 3) | ((y & 1) << 2) | (a & 2) | ((y >> 1) & 1). (행 y 의 0 8 2 10 / 12 4 14 6 / 3 11 1 9 / 15 7 13 5, gl_FragCoord 의 정수 자리를 4 로 나눈 나머지)
const TOON_LOD_FADE_GLSL: &str = "uniform highp float lodFade;
void applyLodFade() {
	ivec2 cell = ivec2(gl_FragCoord.xy) & 3;
	int crossed = cell.x ^ cell.y;
	int ditherIndex = ((crossed & 1) << 3) | ((cell.y & 1) << 2) | (crossed & 2) | ((cell.y >> 1) & 1);
	float threshold = (float(ditherIndex) + 0.5) / 16.0;
	// 조건을 유니폼으로 가르지 않는다. (그 안의 버리기 문을 빠뜨리는 드라이버가 있다, 갤럭시 폴드3 의 Adreno 660)
	bool isAppearing = lodFade >= 0.0;
	if ((isAppearing && threshold >= lodFade) || (!isAppearing && threshold < -lodFade)) {
		discard;
	}
}
";
/// 디더를 넣을 main 머리. (조각 셰이더의 마지막 것, 원본 TOON_LOD_FADE_MAIN_TEXT)
const TOON_LOD_FADE_MAIN_TEXT: &str = "\nvoid main() {\n";

//==============================================================================
/// 조각 셰이더에 LOD 교차 페이드 디더 넣기. (원본 insertLodFadeDither, 마지막 main 을 함수로 감싸고, 새 main 이 그것을 부른 뒤 applyLodFade 를 부른다)
/// - 버리기는 main 의 맨 끝에서 한다. (텍스처를 읽기 전에 버리면 옆 화소의 미분이 틀어져 먼 밉이 읽히고, 알파 시험 그림의 화소가 빠진다) 먼저 끝나는 길이 있어도 되게 본문을 함수로 감싼다.
///
/// # Panics
/// main 이 없으면 패닉한다. (원본은 던진다, 툰 조각 셰이더는 늘 있다)
//==============================================================================
pub(crate) fn insert_lod_fade_dither(fragment_shader: &str) -> String {
	let Some(main_index) = fragment_shader.rfind(TOON_LOD_FADE_MAIN_TEXT) else {
		panic!("toon fragment shader has no main for the LOD fade dither");
	};
	let body_index = main_index + TOON_LOD_FADE_MAIN_TEXT.len();
	format!("{}void drawLodPixel() {{\n{}\n{}void main() {{\n\tdrawLodPixel();\n\tapplyLodFade();\n}}\n", &fragment_shader[..main_index + 1], &fragment_shader[body_index..], TOON_LOD_FADE_GLSL)
}

//==============================================================================
/// 조각 셰이더에 인스턴스마다의 교차 페이드 디더 넣기. (원본 insertInstanceFade, LOD 교차 페이드와 같은 디더, 값만 정점 셰이더가 인스턴스마다 준다, insert_instance_matrix)
/// - 꼴에 행렬 조각이 없으면 글이 그대로다. LOD 페이드와 이름이 달라 둘을 같이 넣어도 된다.
/// - 버리기는 main 의 맨 끝에서 한다. (텍스처를 읽기 전에 버리면 옆 화소의 미분이 틀어져 먼 밉이 읽히고, 알파 시험 그림의 화소가 빠진다) 먼저 끝나는 길이 있어도 되게 본문을 함수로 감싼다.
///
/// # Panics
/// main 이 없으면 패닉한다. (원본은 던진다, 엔진의 조각 셰이더는 늘 있다)
//==============================================================================
pub(crate) fn insert_instance_fade(fragment_shader: String, instance_layout: Option<&ToonInstanceLayout>) -> String {
	if instance_layout.is_none_or(|instance_layout| instance_layout.get_matrix_chunk().is_empty()) {
		return fragment_shader;
	}
	let Some(main_index) = fragment_shader.rfind(TOON_LOD_FADE_MAIN_TEXT) else {
		panic!("fragment shader has no main for the instance fade dither");
	};
	let body_index = main_index + TOON_LOD_FADE_MAIN_TEXT.len();
	let fade_chunk = TOON_LOD_FADE_GLSL.replacen("uniform highp float lodFade;", "flat in highp float instanceFade;", 1).replace("lodFade", "instanceFade").replacen("applyLodFade", "applyInstanceFade", 1);
	format!("{}void drawInstancePixel() {{\n{}\n{}void main() {{\n\tdrawInstancePixel();\n\tapplyInstanceFade();\n}}\n", &fragment_shader[..main_index + 1], &fragment_shader[body_index..], fade_chunk)
}

/// 더하는 갈래의 몸 조각 셰이더 글. (원본 TOON_ADDED_FEATURE_GLSL_TABLE, (이름, 닻 글, 바꿀 글), 켠 갈래만 SOLID_FRAGMENT_BODY 의 닻 글을 바꿔 넣는다, 끈 몸은 글이 그대로라 셈이 늘지 않는다, insert_added_features)
/// - 표 차례대로 바꾼다. 한 갈래가 여러 닻을 바꿀 수 있고, 닻 글은 바꿀 때 본문에 하나뿐이어야 한다. (원본 표와 같은 차례)
/// - shadeGrade 그늘 경계 옮김 텍스처: 마스크 텍스처를 한 번 읽어 RGB 는 그대로 쓰고 A 를 (A x 2 - 1) x shade_grade_strength 로 빛을 받는 몫(shadeOffset)에 더한다.
///   0.5 는 그대로, 밝을수록 빛 쪽, 어두울수록 그늘 쪽으로 경계가 옮는다. 해, 채움 빛, 점광이 모두 받는 몫이다. (마스크 갈래 안이라 마스크를 덜면 같이 빠진다)
///   유니티 툰 셰이더 Shading Grade Map, Shading Position Map (<https://docs.unity3d.com/Packages/com.unity.toonshader@0.16/manual/Basic.html>)
///   "Specifies the position of fixed shadows that fall in 1st shade color areas in UV coordinates."
///   lilToon AO マップ (<https://lilxyzw.github.io/lilToon/ja_JP/color/shadow.html>) "暗い部分ほど影が出やすくなります"
///   언리얼 툰 프로필 diffuse_ramp_offset_texture (<https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/ToonProfileStruct>) "It is recommended for it to be grey scale level in [0, 1], internally remapped to [-1, 1] for positive and negative offset. A distance field is recommended."
/// - maximumBrightness 밝기 천장: 확산 몫을 바탕색 x maximum_brightness 위로 올리지 않는다. (채널마다, 바닥 minimum_brightness 뒤라 clamp(빛, 바닥, 천장) 과 같다, 하이라이트, 림, 빛남은 위에 그대로 더한다)
///   lilToon 明るさの上限 (<https://lilxyzw.github.io/lilToon/ja_JP/base/lighting.html>) "ライティングで明るくなる限度です。白飛びを防ぎます。", 셈 "RGB = clamp(RGB, _LightMinLimit, _LightMaxLimit);"
/// - vertexShade 꼭짓점 그늘: 꼭짓점 무늬 칸(vertexDetail)의 고른 채널로 그늘 문턱을 옮기고(채널 x 2 - 1 에 배를 곱해 빛을 받는 몫에 더함, 해, 채움 빛, 점광 모두)
///   해의 확산 세기를 줄인다. (k = mix(1, 채널, 세기), 해를 받는 몫(그림자를 곱하기 전) c 를 mix(1, c, k) 로, k 가 0 이면 늘 밝음) 값은 기본 블록 유니폼 vertexShadeSettings 하나다.
///   길티기어 Xrd (GDC 2015, <https://gdcvault.com/play/1022031/>) 19 쪽 "We used a channel from the Vertex Colors as an offset on the Threshold."
///   붕괴3rd (<https://docswell.com/s/UnityJapan/KWLQP5-unite-tokyo-20183rd>) 26 쪽 "Vertex color Mask control diffuse intensity", "Facial shading tweak", "Reduce diffuse shading"
/// - sunOverride 해 방향 덮기: 해의 toSun(확산, 하이라이트, 머리카락 하이라이트, 림 그늘, 얼굴 그림자 맵)을 렌더러가 그리기마다 셈해 올린 월드 방향 sunDirectionOverride 로 바꾼다. (그림자 맵은 진짜 해 그대로)
///   길티기어 Xrd (위 주소) 20 쪽 "Each character has his or her own dedicated light vector"
///   유니티 툰 셰이더 _Is_BLD 내장 빛 방향 (<https://github.com/Unity-Technologies/com.unity.toonshader/blob/7b14526/com.unity.toonshader/Runtime/Shaders/UnityToon.shader>)
///   lilToon ライト方向のオーバーライド, オブジェクトの向きに追従 (<https://lilxyzw.github.io/lilToon/ja_JP/base/lighting.html>)
///   명조 (<https://www.unrealengine.com/en-US/developer-interviews/exploring-the-post-apocalyptic-charm-of-asg-open-worlds-in-wuthering-waves>) "we set up an independent character lighting pipeline."
/// - matcapTransform 매트캡 꼴: 흐림(밉 단계), UV 배와 돌림, 카메라 기울임 고정, 마스크 반전. 값은 그리기 유니폼 matcapShape, matcapOptions 다.
///   matcapNormalTexture 매트캡 전용 노멀 맵: 모형 노멀에 그 맵의 노멀을 얹어 매트캡만 그 노멀로 읽는다. (UV 옮김과 xy 배는 그리기 유니폼 matcapNormalUvTransform, matcapNormalScale)
///   유니티 툰 셰이더 MatCap (<https://docs.unity3d.com/Packages/com.unity.toonshader@0.16/manual/MatCap.html>) "Blur MatCap Map using the Mip Map feature.", "Rotating UV of MatCap Map.",
///   "Stabilize Camera rolling when capturing materials with camera.", "When enabled, inverts MatCap Mask Texture colors.", "When enabled, uses a dedicated normal map for MatCap."
/// - rimShade 림 그늘: 프레넬 pow(1 - N.V, fresnelPower) 를 border, feather 로 가른 값 x 세기 x 림 마스크만큼 확산을 림 그늘 색으로 곱한다. (노멀은 모형 노멀과 표면 노멀을 normalStrength 로 섞음) 값은 빛 유니폼 rimShadeColor, rimShadeShape 다.
///   lilToon RimShade (<https://lilxyzw.github.io/lilToon/ja_JP/color/rimshade.html>) "挙動としてはリムライトがそのまま影として動作するようになったもの"
/// - backlight 역광: 해가 뒤에 있을 때 가장자리에 드는 빛을 림에 더한다. 범위 값 mix(dot(N, -T) x 0.5 + 0.5, 1 - N.V, viewInfluence) 를 border, feather 로 가르고, mix(1, 뒤 몫 dot(-T, V), directivity),
///   그림자 받기, 뒷면 끄기를 곱한다. (T 는 해 쪽, V 는 카메라 쪽, 문서에 셈이 없어 칸 이름과 뜻으로 지은 셈이다) 값은 빛 유니폼 backlightColor, backlightShape, backlightOptions 다.
///   lilToon 逆光ライト (<https://lilxyzw.github.io/lilToon/ja_JP/reflections/backlight.html>) "光が後ろから当たった状態（逆光）で特に効果が出るようになっています。"
/// - hatching 해칭: 해를 받는 몫 s(그림자, 얼굴 그림자 맵, 꼭짓점 그늘 뒤, 램프 앞)를 무늬 텍스처의 분포 곡선 p(s) 와 세기로 섞어 해의 램프 좌표로 쓴다. (채움 빛과 점광은 그대로)
///   p(s) 는 s 가 1 이상이면 1, 분포 곡선의 네 자리 Lr, Lg, Lb, La 에서 R, G, B, A 이고 사이는 선형으로 섞으며 La 아래는 A 다. 무늬는 메인 UV(상자 투영이면 상자 UV) x hatchingScale 로 읽는다.
///   값은 그리기 유니폼 hatchingLevels, hatchingSettings 다.
///   언리얼 툰 프로필 shadow_hatching_pattern_texture (<https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/ToonProfileStruct>)
///   "R applied first close onto the lit front surface and progressively G, B and A channels lerped when away from the lit front surface as the shadow/transmittance gets darker.",
///   shadow_hatching_pattern_distribution_ramp "1.0 maps to white, 0.75 to R, 0.5 to G, 0.25 to B, 0.0 to A", shadow_hatching_pattern_size "The multiplier applied on UVs before sampling."
/// - parallax 시차: 모형 노멀의 화면 미분 접선 틀 F 로 시선 V 를 접선 공간 t = transpose(F) x V 로 옮겨 메인 UV 에 t.xy x (높이 - 기준 높이) x 배를 더한다. (높이는 1 이나 컨트롤 텍스처 B)
///   기울인 시선에서 튀지 않게 t.z 로 나누지 않는다. 두 원문에 식이 없어 지은 셈이다. 바탕색, 빛남, 노멀 맵, 마스크, 그늘 색, 컨트롤 텍스처, 해칭이 옮긴 UV 를 읽고 데칼은 제 UV 다. 값은 그리기 유니폼 parallaxSettings 다.
///   붕괴3rd (<https://docswell.com/s/UnityJapan/KWLQP5-unite-tokyo-20183rd>) 28 쪽 "Eye Refraction", "Texture UV offset based on View dir"
///   lilToon 視差マップ (<https://lilxyzw.github.io/lilToon/ja_JP/advanced/parallax.html>) "視線方向に応じてUVをずらすことで擬似的に立体感を出す"
/// - emissionAnimation 빛남 애니메이션: 시간 t 는 프레임 블록의 frameTime 이고 왕복이면 τ = 1 - |fract(t x 0.5) x 2 - 1|, 아니면 τ = t 다. 빛남 텍스처 UV 는 가운데(0.5, 0.5) 둘레로 τ x 돌림 속도만큼 돌리고 τ x 흐름을 더한다.
///   빛남 색에 mix(1, 시간 색, 0.5 + 0.5 sin(t x 속도)) 와 mix(1, 시점 색, (1 - clamp(N.V, 0, 1)) x 몫) 을 곱한다. (N 은 노멀 맵 앞의 모형 노멀, 바탕색 UV 는 그대로)
///   왕복과 시점 색 바꿈은 문서에 식이 없어 칸 이름과 뜻으로 지은 셈이다. 값은 그리기 유니폼 emissionAnimation, emissionColorShift, emissionViewShift 다.
///   유니티 툰 셰이더 Emission (<https://docs.unity3d.com/Packages/com.unity.toonshader@0.16/manual/Emission.html>) "When enabled, the UV and color of the Emission Map animate.", "Emissive color shifts consistent with view angle."
/// - dissolve 디졸브: 디졸브 값이 진행보다 작은 자리를 버리고(비치는 그리기는 불투명도에 남김을 곱함), 경계 폭 안의 바탕색을 디졸브 색 쪽으로 섞고 빛남에 디졸브 색 x 경계 빛남을 더한다. (셈은 toondissolve.rs)
///   알파 시험은 디졸브를 곱하기 앞의 불투명도로 본다. (둘은 서로 닿지 않는다) 바탕색 섞기는 틴트 뒤라 경계 색은 틴트가 물들이지 않는다. 값은 그리기 유니폼 여섯(DISSOLVE_UNIFORM_NAMES)이다.
///   lilToon Dissolve (<https://lilxyzw.github.io/lilToon/ja_JP/advanced/dissolve.html>) "出現・退場アニメーションや変身エフェクト、部分的に溶ける表現"
/// - surfaceCoverage 면과 알파: 뒷면의 노멀을 보이는 쪽으로 뒤집고(LitMaterial 의 readSurface 와 같다, 본문의 normalize(worldNormal) 을 모두 바꾼다, compose_toon_base_program_sources),
///   textureAlphaIgnored 가 1 이면 바탕 텍스처의 알파를 불투명도에 곱하지 않는다. (LitMaterial 의 opaqueAlpha 와 같다)
///   glTF 2.0 #double-sided "the back-face MUST have its normals reversed before the lighting equation is evaluated.", #alpha-coverage "OPAQUE - The rendered output is fully opaque and any alpha value is ignored."
/// - uvMotion 텍스처 좌표의 움직임: 바탕 UV 에 돌림과 마스크를 건 옮김을 건다. (셈은 toonuvmotion.rs) 바탕 UV 를 읽는 텍스처(바탕색, 빛남, 노멀 맵, 마스크, 그늘 색, 컨트롤, 해칭)가 같이 움직인다.
/// - rimLift 림 들기: 림의 거듭제곱에 드는 1 - N.V 에 값을 더한다. (0 ~ 1 로 자름) 값은 빛 유니폼 rimLift 다.
///   VRMC_materials_mtoon (<https://github.com/vrm-c/vrm-specification/tree/master/specification/VRMC_materials_mtoon-1.0>) "parametricRimLiftFactor"
const TOON_ADDED_FEATURE_GLSL_TABLE: [(&str, &str, &str); 36] = [
	("shadeGrade", "\t\tvec3 mask = texture(surfaceMaskTexture, uv).rgb;\n", "\t\tvec4 maskTexel = texture(surfaceMaskTexture, uv);\n\t\tvec3 mask = maskTexel.rgb;\n\t\t// 그늘 경계 옮김: A 를 -1 ~ 1 로 펴 shadeGradeStrength(normalSettings.w) 를 곱해 빛을 받는 몫에 더한다. (0.5 는 그대로)\n\t\tsurface.shadeOffset += (maskTexel.a * 2.0 - 1.0) * normalSettings.w;\n"),
	("maximumBrightness", "\t\tcolor = max(albedo * lighting.irradiance * diffuseScale, albedo * surfaceSettings.y) + ", "\t\t// 밝기 천장: 확산 몫을 바탕색 x maximumBrightness(hairHighlightSettings.w) 위로 올리지 않는다. (lilToon 의 明るさの上限)\n\t\tcolor = min(max(albedo * lighting.irradiance * diffuseScale, albedo * surfaceSettings.y), albedo * hairHighlightSettings.w) + "),
	("vertexShade", "vec3 shadeColorTexel;\nfloat faceLitAmount;\n", "// 꼭짓점 그늘 값. (x 문턱 채널, y 문턱 배, z 확산 채널, w 확산 세기, 채널 -1 은 없음, 0 ~ 3 은 무늬 칸 x ~ w)\nuniform vec4 vertexShadeSettings;\n// 무늬 칸의 한 채널. (채널 0 ~ 3)\nfloat readVertexShadeChannel(float channel) {\n\treturn dot(surfaceDetail, vec4(equal(vec4(channel), vec4(0.0, 1.0, 2.0, 3.0))));\n}\nvec3 shadeColorTexel;\nfloat faceLitAmount;\n"),
	("vertexShade", "\tsurface.shadeOffset = shadeOffset;\n", "\tsurface.shadeOffset = shadeOffset;\n\tif (vertexShadeSettings.x >= 0.0) {\n\t\t// 꼭짓점 그늘 문턱: 채널을 -1 ~ 1 로 펴 문턱 배를 곱해 빛을 받는 몫에 더한다. (0.5 는 그대로)\n\t\tsurface.shadeOffset += (readVertexShadeChannel(vertexShadeSettings.x) * 2.0 - 1.0) * vertexShadeSettings.y;\n\t}\n"),
	("vertexShade", "\tvec3 sunRamp = readShadeRamp(sunCoordinate);\n", "\tif (vertexShadeSettings.z >= 0.0) {\n\t\t// 꼭짓점 확산 세기: 해를 받는 몫(그림자를 곱하기 전) c 를 mix(1, c, k) 로, k = mix(1, 채널, 확산 세기). (k 가 0 이면 늘 밝음)\n\t\tfloat diffuseAmount = mix(1.0, readVertexShadeChannel(vertexShadeSettings.z), vertexShadeSettings.w);\n\t\tsunCoordinate = mix(shadow, sunCoordinate, diffuseAmount);\n\t\tsunLevelCosine = mix(shadow, sunLevelCosine, diffuseAmount);\n\t}\n\tvec3 sunRamp = readShadeRamp(sunCoordinate);\n"),
	("sunOverride", "vec3 shadeColorTexel;\nfloat faceLitAmount;\n", "// 해 방향 덮기. (빛이 나아가는 월드 방향, 렌더러가 그리기마다 그리기 꼴로 셈해 올린다)\nuniform vec3 sunDirectionOverride;\nvec3 shadeColorTexel;\nfloat faceLitAmount;\n"),
	("sunOverride", "\t\tvec3 toSun = -normalize(sunDirection);\n", "\t\tvec3 toSun = -normalize(sunDirectionOverride);\n"),
	("sunOverride", "\n\tvec3 toSun = -normalize(sunDirection);\n", "\n\t// 해 방향 덮기: 해의 확산, 하이라이트, 머리카락 하이라이트, 림 그늘이 덮은 방향을 쓴다. (그림자 맵은 진짜 해 그대로)\n\tvec3 toSun = -normalize(sunDirectionOverride);\n"),
	("rampRows", "\tsurface.uv1 = surfaceUv1;\n", "\tsurface.uv1 = surfaceUv1;\n\t// 램프 줄: 그리기가 고른 확산 줄(rampRow)을 확산 줄 수 안으로 막아 그 줄의 가운데를 읽는다. (v = (줄 + 0.5) / 전체 줄 수)\n\trampTextureRow = min(rampRow, rampTextureRows.x - 1.0);\n\trampTextureV = (rampTextureRow + 0.5) / rampTextureRows.y;\n"),
	("rampRowControl", "\trampTextureRow = min(rampRow, rampTextureRows.x - 1.0);\n", "\t// 컨트롤 텍스처 G 로 줄 고르기: 0 ~ 1 을 확산 줄 0 ~ (확산 줄 수 - 1) 로 반올림한다. (한 재질에 여러 줄의 램프를 섞는다)\n\trampTextureRow = floor(texture(controlTexture, uv).g * (rampTextureRows.x - 1.0) + 0.5);\n"),
	("specularRamp", "\t\tsurface.matcapMask = mask.b;\n", "\t\tsurface.matcapMask = mask.b;\n\t\t// 반사 램프 좌표 옮김: A 를 -1 ~ 1 로 펴 specularRampOffsetStrength 를 곱한다. (언리얼 툰 프로필의 specular_ramp_offset_texture, 그늘 경계 옮김과 같은 채널)\n\t\tspecularRampOffset = (texture(surfaceMaskTexture, uv).a * 2.0 - 1.0) * specularRampOffsetStrength;\n"),
	("specularRamp", "\t\tspecularSum += readLightColor(sunLightColor, lightColorUsage.z) * directOcclusion * readToonSpecular(normal, toSun, viewDirection) * sunLevel;\n", "\t\t// 반사 램프: 블린 퐁 값을 램프 좌표로 읽은 색이 0.5 문턱과 하이라이트 색을 대신한다. (붕괴3rd 의 Specular ramp, 언리얼 툰 프로필의 specular_ramp)\n\t\tfloat sunBlinn = pow(max(dot(normal, normalize(toSun + viewDirection)), 0.0), specularLight.y);\n\t\tspecularSum += readLightColor(sunLightColor, lightColorUsage.z) * directOcclusion * readSpecularRamp(sunBlinn, max(fwidth(sunBlinn), 0.0001)) * sunLevel;\n"),
	("specularRamp", "readToonSpecularWithWidth(blinn, specularEdgeWidth) * level;\n", "readSpecularRamp(blinn, specularEdgeWidth) * level;\n"),
	("specularRamp", "\tlighting.specular = hasSpecular ? specularSum * specularColor * specularLight.x * specularNormalization : vec3(0.0);\n", "\t// 반사 램프는 색을 램프가 정해 하이라이트 색을 곱하지 않는다.\n\tlighting.specular = hasSpecular ? specularSum * specularLight.x * specularNormalization : vec3(0.0);\n"),
	("matcapTransform", "#ifdef VANILLA_COLOR_SPACE_LINEAR\n\t\tvec3 matcap = texture(matcapTexture, vec2(viewNormal.x * 0.5 + 0.5, 0.5 - viewNormal.y * 0.5)).rgb * mix(vec3(1.0), sunLightColor, lightColorUsageExtra.y);\n#else\n\t\tvec3 matcap = toLinear(texture(matcapTexture, vec2(viewNormal.x * 0.5 + 0.5, 0.5 - viewNormal.y * 0.5)).rgb) * mix(vec3(1.0), sunLightColor, lightColorUsageExtra.y);\n#endif\n\t\tfloat matcapAmount = matcapSettings.y * surface.matcapMask;\n", "\t\t// 매트캡 꼴: 보기 노멀의 UV 자리(가운데 0, v 는 아래로)를 기울임 고정이면 카메라 기울임만큼 되돌려 돌리고(천사 고리와 같은 cameraRoll), matcapUvRotation 만큼 돌리고, UV 배로 나눠 읽는다.\n\t\t// 흐림은 밉 단계(textureLod, 밉이 없는 텍스처는 0 단계)다. 마스크 반전이면 1 - 매트캡 마스크다. (유니티 툰 셰이더의 MatCap)\n\t\tvec2 matcapOffset = vec2(viewNormal.x, -viewNormal.y) * 0.5;\n\t\tif (matcapOptions.x > 0.5) {\n\t\t\tmatcapOffset = vec2(matcapOffset.x * cameraRoll.x - matcapOffset.y * cameraRoll.y, matcapOffset.x * cameraRoll.y + matcapOffset.y * cameraRoll.x);\n\t\t}\n\t\tmatcapOffset = vec2(matcapOffset.x * matcapShape.z - matcapOffset.y * matcapShape.w, matcapOffset.x * matcapShape.w + matcapOffset.y * matcapShape.z);\n\t\tvec2 matcapUv = matcapOffset * matcapShape.y + 0.5;\n#ifdef VANILLA_COLOR_SPACE_LINEAR\n\t\tvec3 matcap = textureLod(matcapTexture, matcapUv, matcapShape.x).rgb * mix(vec3(1.0), sunLightColor, lightColorUsageExtra.y);\n#else\n\t\tvec3 matcap = toLinear(textureLod(matcapTexture, matcapUv, matcapShape.x).rgb) * mix(vec3(1.0), sunLightColor, lightColorUsageExtra.y);\n#endif\n\t\tfloat matcapAmount = matcapSettings.y * (matcapOptions.y > 0.5 ? 1.0 - surface.matcapMask : surface.matcapMask);\n"),
	("matcapNormalTexture", "\tif (TOON_USES_MATCAP) {\n\t\tvec3 viewNormal = normalize(viewRotation * surface.normal);\n", "\tif (TOON_USES_MATCAP) {\n\t\t// 매트캡 전용 노멀 맵: 모형 노멀에 그 맵의 노멀(xy 배 matcapNormalScale, UV 는 matcapNormalUvTransform 으로 옮김)을 얹은 노멀로 매트캡을 읽는다. (표면 노멀 맵과 따로)\n\t\tvec2 matcapNormalUv = surfaceUv * matcapNormalUvTransform.zw + matcapNormalUvTransform.xy;\n\t\tvec3 matcapMapNormal = texture(matcapNormalTexture, matcapNormalUv).xyz * 2.0 - 1.0;\n\t\t// 두 채널(BC5) 맵이면 xy 에서 z 를 되살린다.\n\t\tif (isMatcapNormalTwoChannel > 0.5) {\n\t\t\tmatcapMapNormal.z = sqrt(max(0.0, 1.0 - dot(matcapMapNormal.xy, matcapMapNormal.xy)));\n\t\t}\n\t\tvec3 matcapNormal = normalize(readTangentFrame(normalize(worldNormal), matcapNormalUv) * vec3(matcapMapNormal.xy * matcapNormalScale, matcapMapNormal.z));\n\t\tvec3 viewNormal = normalize(viewRotation * matcapNormal);\n"),
	("hatching", "\tsurface.glow = surfaceMaterial.x;\n", "\t// 해칭 무늬: 메인 UV(상자 투영이면 상자 UV, 시차면 옮긴 UV) x hatchingScale 로 읽는다. (모든 화소가 함께 도는 표면 셈에서 읽어 화면 미분이 바르다)\n\thatchingTexel = texture(hatchingTexture, uv * hatchingSettings.x);\n\tsurface.glow = surfaceMaterial.x;\n"),
	("hatching", "\tvec3 sunRamp = readShadeRamp(sunCoordinate);\n", "\t// 해칭: 해를 받는 몫(그림자, 얼굴 그림자 맵, 꼭짓점 그늘 뒤)을 무늬의 분포 곡선으로 읽은 값과 세기로 섞어 램프 좌표로 쓴다. (채움 빛과 점광은 그대로)\n\tsunCoordinate = mix(sunCoordinate, readHatchingPattern(sunCoordinate), hatchingSettings.y);\n\tvec3 sunRamp = readShadeRamp(sunCoordinate);\n"),
	("parallax", "\tif (TOON_USES_BASE_TEXTURE) {\n", "\t// 시차: 모형 노멀의 접선 틀로 시선을 접선 공간에 옮겨 그 xy 에 (높이 - 기준 높이) x 배를 곱한 만큼 메인 UV 를 옮긴다. (높이는 1 이나 컨트롤 텍스처 B, 기울인 시선에서 튀지 않게 z 로 나누지 않는다)\n\tvec3 parallaxView = readViewDirection() * readTangentFrame(normalize(worldNormal), uv);\n\tfloat parallaxHeight = 1.0;\n\tif (parallaxSettings.z > 0.5) {\n\t\tparallaxHeight = texture(controlTexture, uv).b;\n\t}\n\tuv += parallaxView.xy * (parallaxHeight - parallaxSettings.y) * parallaxSettings.x;\n\tif (TOON_USES_BASE_TEXTURE) {\n"),
	("emissionAnimation", "\tvec3 emission = toLinear(emissiveColor.rgb) * emissiveColor.a;\n", "\tvec3 emission = toLinear(emissiveColor.rgb) * emissiveColor.a;\n\t// 빛남 애니메이션: 빛남 텍스처 UV 를 가운데 둘레로 돌리고 흐르게 한다. (왕복이면 시간을 0 에서 1 로 갔다 0 으로 접는다)\n\tfloat emissionTime = emissionAnimation.w > 0.5 ? 1.0 - abs(fract(frameTime * 0.5) * 2.0 - 1.0) : frameTime;\n\tfloat emissionAngle = emissionTime * emissionAnimation.z;\n\tvec2 emissionOffset = uv - 0.5;\n\tvec2 emissionUv = vec2(emissionOffset.x * cos(emissionAngle) - emissionOffset.y * sin(emissionAngle), emissionOffset.x * sin(emissionAngle) + emissionOffset.y * cos(emissionAngle)) + 0.5 + emissionTime * emissionAnimation.xy;\n\t// 시간 색과 시점 색을 빛남 색에 곱한다. (시점 색은 가장자리일수록, 노멀 맵 앞의 모형 노멀로 센다)\n\temission *= mix(vec3(1.0), toLinear(emissionColorShift.rgb), 0.5 + 0.5 * sin(frameTime * emissionColorShift.a));\n\temission *= mix(vec3(1.0), toLinear(emissionViewShift.rgb), (1.0 - clamp(dot(normalize(worldNormal), readViewDirection()), 0.0, 1.0)) * emissionViewShift.a);\n"),
	("emissionAnimation", "\t\temission *= texture(emissiveTexture, uv).rgb;\n", "\t\temission *= texture(emissiveTexture, emissionUv).rgb;\n"),
	("emissionAnimation", "\t\temission *= toLinear(texture(emissiveTexture, uv).rgb);\n", "\t\temission *= toLinear(texture(emissiveTexture, emissionUv).rgb);\n"),
	("dissolve", "\tvec3 emission = surface.emission + albedo * surface.glow * glowScale;\n", "\t// 디졸브: 녹은 자리를 버리고(비치는 그리기는 불투명도에 남김을 곱함), 경계 폭 안의 바탕색을 디졸브 색 쪽으로 섞고 빛남을 더한다.\n\tfloat dissolveValue = readDissolveValue();\n\tsurface.alpha *= applyDissolve(dissolveValue);\n\tfloat dissolveEdge = readDissolveEdge(dissolveValue);\n\tvec3 dissolveEdgeColor = toLinear(dissolveColor.rgb);\n\talbedo = mix(albedo, dissolveEdgeColor, dissolveEdge);\n\tvec3 emission = surface.emission + albedo * surface.glow * glowScale + dissolveEdgeColor * (dissolveColor.a * dissolveEdge);\n"),
	("rimShade", "\tlighting.irradiance = irradiance;\n", "\t// 림 그늘: 가장자리(프레넬)를 림 그늘 색으로 곱해 확산(바탕빛, 채움 빛, 점광 포함)을 그늘처럼 어둡게 한다. (노멀은 모형 노멀과 표면 노멀을 노멀 맵 세기로 섞고, 림 마스크가 곱해진다)\n\tvec3 rimShadeNormal = normalize(mix(normalize(worldNormal), normal, rimShadeShape.w));\n\tfloat rimShadeTerm = pow(1.0 - clamp(dot(rimShadeNormal, viewDirection), 0.0, 1.0), rimShadeShape.z);\n\tfloat rimShadeFeather = max(rimShadeShape.y, max(fwidth(rimShadeTerm), 0.0001));\n\tirradiance *= mix(vec3(1.0), rimShadeColor.rgb, smoothstep(rimShadeShape.x - rimShadeFeather, rimShadeShape.x + rimShadeFeather, rimShadeTerm) * rimShadeColor.a * surface.rimMask);\n\tlighting.irradiance = irradiance;\n"),
	("backlight", "\tlighting.shadow = shadow;\n", "\t// 역광: 해가 뒤에 있을 때 가장자리에 드는 빛을 림에 더한다. (림의 빛 색 쓰기와 림 마스크를 같이 쓴다)\n\t// 범위 값은 해 반대쪽 반 램버트와 프레넬을 시선 방향의 영향도로 섞은 것, 지향성은 해에서 오는 빛이 카메라 쪽으로 향하는 몫을 곱하는 몫이다.\n\tfloat backlightBehind = clamp(dot(-toSun, viewDirection), 0.0, 1.0);\n\tfloat backlightTerm = mix(dot(normal, -toSun) * 0.5 + 0.5, 1.0 - clamp(dot(normal, viewDirection), 0.0, 1.0), backlightShape.w);\n\tfloat backlightFeather = max(backlightShape.y, max(fwidth(backlightTerm), 0.0001));\n\tfloat backlightAmount = smoothstep(backlightShape.x - backlightFeather, backlightShape.x + backlightFeather, backlightTerm) * mix(1.0, backlightBehind, backlightShape.z) * mix(1.0, shadow, backlightOptions.x);\n\tif (!gl_FrontFacing && backlightOptions.y > 0.5) {\n\t\tbacklightAmount = 0.0;\n\t}\n\tlighting.rim += backlightColor * mix(vec3(1.0), sunLightColor, lightColorUsage.w) * backlightAmount;\n\tlighting.shadow = shadow;\n"),
	("lightProbeDiffuse", "\tvec3 irradiance = sunLight + mix(groundColor, skyColor, normal.y * 0.5 + 0.5) * ambientOcclusion;\n", "\t// 라이트 프로브 바탕빛: 하늘과 땅 반구 대신 물체 자리의 프로브를 받는다. (프로브의 빛은 방사 휘도라 뒤의 ÷π 를 미리 되돌린다)\n\tvec3 irradiance = sunLight + readLightProbeIrradiance(normal) * (energyNormalized > 0.5 ? 3.14159265 : 1.0) * ambientOcclusion;\n"),
	("lightProbeDiffuse", "\tvec3 irradiance = sunLight + mix(groundColor, skyColor, normal.y * 0.5 + 0.5);\n", "\tvec3 irradiance = sunLight + readLightProbeIrradiance(normal) * (energyNormalized > 0.5 ? 3.14159265 : 1.0);\n"),
	("lightmapDiffuse", "\tvec3 irradiance = sunLight + mix(groundColor, skyColor, normal.y * 0.5 + 0.5) * ambientOcclusion;\n", "\t// 라이트맵 바탕빛: 하늘과 땅 반구 대신 구운 빛을 받는다. (구운 빛은 방사 휘도라 뒤의 ÷π 를 미리 되돌린다)\n\tvec3 irradiance = sunLight + readLightmapIrradiance(surface.uv1, normal, normalize(worldNormal)) * (energyNormalized > 0.5 ? 3.14159265 : 1.0) * ambientOcclusion;\n"),
	("lightmapDiffuse", "\tvec3 irradiance = sunLight + mix(groundColor, skyColor, normal.y * 0.5 + 0.5);\n", "\tvec3 irradiance = sunLight + readLightmapIrradiance(surface.uv1, normal, normalize(worldNormal)) * (energyNormalized > 0.5 ? 3.14159265 : 1.0);\n"),
	("environmentDiffuse", "\tvec3 irradiance = sunLight + mix(groundColor, skyColor, normal.y * 0.5 + 0.5) * ambientOcclusion;\n", "\t// 환경 바탕빛: 하늘과 땅 반구 대신 환경의 구면 조화 함수를 받는다. (환경의 빛은 방사 휘도라 뒤의 ÷π 를 미리 되돌린다)\n\tvec3 irradiance = sunLight + readEnvironmentIrradiance(normal) * (energyNormalized > 0.5 ? 3.14159265 : 1.0) * ambientOcclusion;\n"),
	("environmentDiffuse", "\tvec3 irradiance = sunLight + mix(groundColor, skyColor, normal.y * 0.5 + 0.5);\n", "\tvec3 irradiance = sunLight + readEnvironmentIrradiance(normal) * (energyNormalized > 0.5 ? 3.14159265 : 1.0);\n"),
	("ambientOcclusionColor", "\tfloat ambientOcclusion = readAmbientOcclusion();\n\tfloat directOcclusion = 1.0 - ambientOcclusionDirectLightingStrength * (1.0 - ambientOcclusion);\n", "\t// 모서리 어둠의 색: 보임 하나 대신 채널마다의 보임을 바탕빛과 직접 빛에 곱한다. (고정 색이나 바탕색으로 물드는 다중 반사)\n\tvec3 ambientOcclusion = readAmbientOcclusionColor(readAmbientOcclusion(), occlusionAlbedo);\n\tvec3 directOcclusion = 1.0 - ambientOcclusionDirectLightingStrength * (1.0 - ambientOcclusion);\n"),
	("ambientOcclusionColor", "\t\tToonLighting lighting = readLighting(surface);\n", "\t\tocclusionAlbedo = albedo;\n\t\tToonLighting lighting = readLighting(surface);\n"),
	("surfaceCoverage", "\t\topacity *= texel.a;\n", "\t\topacity *= mix(texel.a, 1.0, textureAlphaIgnored);\n"),
	("uvMotion", "\tvec2 uv = surfaceUv * uvTransform.zw + uvTransform.xy;\n", "\tvec2 uv = applyUvMotion(surfaceUv * uvTransform.zw, uvTransform.xy);\n"),
	("rimLift", "\t\tfloat rimTerm = pow(1.0 - clamp(dot(normal, viewDirection), 0.0, 1.0), rimLight.a);\n", "\t\tfloat rimTerm = pow(clamp(1.0 - dot(normal, viewDirection) + rimLift, 0.0, 1.0), rimLight.a);\n"),
];

/// 해 그림자 받기 함수를 바꾸는 머리 글의 이름. (원본 TOON_SHADOW_REGION_FEATURE, 표에서만 쓴다, 갈래 비트가 아니다, characterShadow 와 shadowExtinction 가운데 하나라도 켜면 소스 짓기가 넣는다)
const TOON_SHADOW_REGION_FEATURE: &str = "shadowRegion";
/// 캐릭터 그림자 칸의 몸 정점 셰이더 글. (원본 TOON_CHARACTER_SHADOW_VERTEX_GLSL_TABLE, 칸 자리를 장면 칸과 같은 셈으로 낸다)
const TOON_CHARACTER_SHADOW_VERTEX_GLSL_TABLE: [(&str, &str, &str); 2] = [("characterShadow", CHARACTER_SHADOW_VERTEX_HEAD_ANCHOR, CHARACTER_SHADOW_VERTEX_HEAD_GLSL), ("characterShadow", CHARACTER_SHADOW_VERTEX_BODY_ANCHOR, CHARACTER_SHADOW_VERTEX_BODY_GLSL)];

/// 더하는 갈래의 몸 조각 셰이더 머리 글. (원본 TOON_ADDED_FEATURE_HEAD_GLSL_TABLE, 켠 갈래만 SOLID_FRAGMENT_HEAD 의 닻 글을 바꿔 넣는다, 본문 표와 같은 꼴, 원본 표와 같은 차례)
/// - rampRows 여러 줄 램프: 램프 텍스처를 읽는 세 함수(readShadeRamp, readShadeRampWithWidth, readShadeLevelRange)의 v 0.5 를 고른 줄의 v 로 바꾼다. (줄 r 은 (r + 0.5) / 전체 줄 수)
///   본문에서 그리기의 rampRow 를 확산 줄 수 안으로 막아 줄을 고르고, rampRowControl 이면 컨트롤 텍스처 G x (확산 줄 수 - 1) 을 반올림한 줄이다. 값은 빛 유니폼 rampTextureRows 와 그리기 유니폼 rampRow 다.
///   붕괴3rd (<https://docswell.com/s/UnityJapan/KWLQP5-unite-tokyo-20183rd>) 23 쪽 "Multi-Channel 2D Ramp", 25 쪽 "For both diffuse & highlight"
/// - specularRamp 반사 램프: 해와 점광의 하이라이트를 블린 퐁 값 + 좌표 옮김을 램프 좌표로 읽은 색으로 바꾼다. (0.5 문턱과 하이라이트 색 곱을 대신한다)
///   램프 텍스처의 반사 줄(확산 줄 수 + 고른 줄)이 먼저, 다음은 반사 램프 칸(그늘 램프 칸과 같은 셈, 4 칸까지)이다. 좌표 옮김은 (마스크 텍스처 A x 2 - 1) x specularRampOffsetStrength 다.
///   붕괴3rd (위 주소) 23 쪽 "Specular ramp"
///   언리얼 툰 프로필 specular_ramp, specular_ramp_offset_texture (<https://dev.epicgames.com/documentation/en-us/unreal-engine/python-api/class/ToonProfileStruct>) "Defines the specular ramp."
/// - hatching, parallax, emissionAnimation 은 그 유니폼(과 해칭 무늬 읽기 함수)을 선언한다. (셈은 본문 표의 머리말)
/// - dissolve 는 디졸브 유니폼과 함수(dissolve_fragment_glsl_source)를 넣는다. (바깥선, 그림자 깊이, 선의 판과 같은 글)
/// - characterShadow 와 shadowExtinction 은 정의를 넣고, 둘 가운데 하나라도 켜면 해 그림자 받기 함수를 SHADOW_REGION_GLSL 로 바꾼다. (TOON_SHADOW_REGION_FEATURE)
///   shadowExtinction 은 비교 샘플러 선언도 날 깊이 샘플러로 바꾼다. (렌더러가 그 유닛에 비교를 끈 샘플러 객체를 묶는다)
const TOON_ADDED_FEATURE_HEAD_GLSL_TABLE: [(&str, &str, &str); 26] = [
	("rampRows", "uniform float rampTextureEnabled;\nuniform sampler2D rampTexture;\n", "uniform float rampTextureEnabled;\nuniform sampler2D rampTexture;\n// 여러 줄 램프. (x 확산 줄 수, y 전체 줄 수, 줄 r 은 v = (r + 0.5) / 전체 줄 수, 반사 줄은 확산 줄 수만큼 아래)\n#define TOON_RAMP_ROWS\nuniform vec2 rampTextureRows;\n// 그리기가 고른 확산 줄. (0 부터, 셰이더가 확산 줄 수 - 1 로 막는다)\nuniform float rampRow;\n// 이 화소가 읽는 확산 줄과 그 v. (readSurface 가 정한다)\nfloat rampTextureRow = 0.0;\nfloat rampTextureV = 0.5;\n"),
	("rampRows", "vec3 readShadeRamp(float coordinate) {\n\tif (TOON_USES_RAMP_TEXTURE) {\n#ifdef VANILLA_COLOR_SPACE_LINEAR\n\t\treturn textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), 0.5), 0.0).rgb;\n#else\n\t\treturn toLinear(textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), 0.5), 0.0).rgb);\n", "vec3 readShadeRamp(float coordinate) {\n\tif (TOON_USES_RAMP_TEXTURE) {\n#ifdef VANILLA_COLOR_SPACE_LINEAR\n\t\treturn textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), rampTextureV), 0.0).rgb;\n#else\n\t\treturn toLinear(textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), rampTextureV), 0.0).rgb);\n"),
	("rampRows", "vec3 readShadeRampWithWidth(float coordinate, float edgeWidth) {\n\tif (TOON_USES_RAMP_TEXTURE) {\n#ifdef VANILLA_COLOR_SPACE_LINEAR\n\t\treturn textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), 0.5), 0.0).rgb;\n#else\n\t\treturn toLinear(textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), 0.5), 0.0).rgb);\n", "vec3 readShadeRampWithWidth(float coordinate, float edgeWidth) {\n\tif (TOON_USES_RAMP_TEXTURE) {\n#ifdef VANILLA_COLOR_SPACE_LINEAR\n\t\treturn textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), rampTextureV), 0.0).rgb;\n#else\n\t\treturn toLinear(textureLod(rampTexture, vec2(clamp(coordinate, 0.0, 1.0), rampTextureV), 0.0).rgb);\n"),
	("rampRows", "\t\tbottom = readLuminance(textureLod(rampTexture, vec2(0.0, 0.5), 0.0).rgb);\n\t\ttop = readLuminance(textureLod(rampTexture, vec2(1.0, 0.5), 0.0).rgb);\n#else\n\t\tbottom = readLuminance(toLinear(textureLod(rampTexture, vec2(0.0, 0.5), 0.0).rgb));\n\t\ttop = readLuminance(toLinear(textureLod(rampTexture, vec2(1.0, 0.5), 0.0).rgb));\n", "\t\tbottom = readLuminance(textureLod(rampTexture, vec2(0.0, rampTextureV), 0.0).rgb);\n\t\ttop = readLuminance(textureLod(rampTexture, vec2(1.0, rampTextureV), 0.0).rgb);\n#else\n\t\tbottom = readLuminance(toLinear(textureLod(rampTexture, vec2(0.0, rampTextureV), 0.0).rgb));\n\t\ttop = readLuminance(toLinear(textureLod(rampTexture, vec2(1.0, rampTextureV), 0.0).rgb));\n"),
	("specularRamp", "uniform vec3 specularLight;\nuniform vec3 specularColor;\n", "uniform vec3 specularLight;\nuniform vec3 specularColor;\n// 반사 램프 칸. (칸마다 자리, 부드러움, 선형 색, 2 ~ 4 칸, 0 이면 램프 텍스처의 반사 줄이나 0.5 문턱)\nuniform int specularStopCount;\nuniform float specularStopPositions[4];\nuniform float specularStopFeathers[4];\nuniform vec3 specularStopColors[4];\n// 반사 램프 좌표 옮김 세기. (그리기마다, 마스크 텍스처 A 를 -1 ~ 1 로 펴 곱한다)\nuniform float specularRampOffsetStrength;\n// 이 화소의 반사 램프 좌표 옮김. (readSurface 가 정한다)\nfloat specularRampOffset = 0.0;\n"),
	("specularRamp", "float readToonSpecularWithWidth(float blinn, float edgeWidth) {\n\treturn mix(smoothstep(0.5 - edgeWidth, 0.5 + edgeWidth, blinn), blinn, specularLight.z);\n}\n", "float readToonSpecularWithWidth(float blinn, float edgeWidth) {\n\treturn mix(smoothstep(0.5 - edgeWidth, 0.5 + edgeWidth, blinn), blinn, specularLight.z);\n}\n// 반사 램프 읽기. (블린 퐁 값과 좌표 옮김의 합을 램프 좌표로, 램프 텍스처의 반사 줄이 먼저, 다음은 반사 램프 칸, 둘 다 없으면 0.5 문턱 x 하이라이트 색)\nvec3 readSpecularRamp(float blinn, float edgeWidth) {\n\tfloat coordinate = blinn + specularRampOffset;\n#ifdef TOON_RAMP_ROWS\n\tif (TOON_USES_RAMP_TEXTURE && rampTextureRows.y > rampTextureRows.x + 0.5) {\n\t\tvec2 rampUv = vec2(clamp(coordinate, 0.0, 1.0), (rampTextureRows.x + rampTextureRow + 0.5) / rampTextureRows.y);\n#ifdef VANILLA_COLOR_SPACE_LINEAR\n\t\treturn textureLod(rampTexture, rampUv, 0.0).rgb;\n#else\n\t\treturn toLinear(textureLod(rampTexture, rampUv, 0.0).rgb);\n#endif\n\t}\n#endif\n\tif (specularStopCount >= 2) {\n\t\tvec3 color = specularStopColors[0];\n\t\tfor (int index = 1; index < 4; ++index) {\n\t\t\tif (index >= specularStopCount) {\n\t\t\t\tbreak;\n\t\t\t}\n\t\t\tfloat feather = max(specularStopFeathers[index], edgeWidth);\n\t\t\tcolor = mix(color, specularStopColors[index], clamp((coordinate - specularStopPositions[index] + feather) / feather, 0.0, 1.0));\n\t\t}\n\t\treturn color;\n\t}\n\treturn specularColor * mix(smoothstep(0.5 - edgeWidth, 0.5 + edgeWidth, coordinate), coordinate, specularLight.z);\n}\n"),
	("matcapTransform", "uniform sampler2D matcapTexture;\n", "uniform sampler2D matcapTexture;\n// 매트캡 꼴. (x 흐림 밉 단계, y 1 / UV 배, z 와 w 는 UV 돌림의 cos 와 sin)\nuniform vec4 matcapShape;\n// 매트캡 고르기. (x 기울임 고정, y 마스크 반전, 켜면 1)\nuniform vec2 matcapOptions;\n"),
	("matcapNormalTexture", "uniform sampler2D matcapTexture;\n", "uniform sampler2D matcapTexture;\n// 매트캡 전용 노멀 맵과 그 xy 배, UV 옮김. (u, v, u 배, v 배)\nuniform sampler2D matcapNormalTexture;\nuniform float matcapNormalScale;\nuniform vec4 matcapNormalUvTransform;\nuniform float isMatcapNormalTwoChannel;\n"),
	("hatching", "uniform sampler2D controlTexture;\n", "uniform sampler2D controlTexture;\n// 해칭 무늬 텍스처와 분포 곡선. (levels 는 R, G, B, A 의 받는 몫 자리, settings 는 x UV 배, y 세기)\nuniform sampler2D hatchingTexture;\nuniform vec4 hatchingLevels;\nuniform vec2 hatchingSettings;\n// 이 화소의 해칭 무늬 텍셀. (readSurface 가 정한다)\nvec4 hatchingTexel = vec4(1.0);\n// 해칭 무늬 값. (받는 몫 1 이상은 흰색 1, 분포 곡선의 네 자리에서 R, G, B, A, 사이는 선형으로 섞고 A 자리 아래는 A)\nfloat readHatchingPattern(float coordinate) {\n\tif (coordinate >= 1.0) {\n\t\treturn 1.0;\n\t}\n\tif (coordinate >= hatchingLevels.x) {\n\t\treturn mix(hatchingTexel.r, 1.0, clamp((coordinate - hatchingLevels.x) / max(1.0 - hatchingLevels.x, 0.00001), 0.0, 1.0));\n\t}\n\tif (coordinate >= hatchingLevels.y) {\n\t\treturn mix(hatchingTexel.g, hatchingTexel.r, clamp((coordinate - hatchingLevels.y) / max(hatchingLevels.x - hatchingLevels.y, 0.00001), 0.0, 1.0));\n\t}\n\tif (coordinate >= hatchingLevels.z) {\n\t\treturn mix(hatchingTexel.b, hatchingTexel.g, clamp((coordinate - hatchingLevels.z) / max(hatchingLevels.y - hatchingLevels.z, 0.00001), 0.0, 1.0));\n\t}\n\tif (coordinate >= hatchingLevels.w) {\n\t\treturn mix(hatchingTexel.a, hatchingTexel.b, clamp((coordinate - hatchingLevels.w) / max(hatchingLevels.z - hatchingLevels.w, 0.00001), 0.0, 1.0));\n\t}\n\treturn hatchingTexel.a;\n}\n"),
	("parallax", "uniform sampler2D controlTexture;\n", "uniform sampler2D controlTexture;\n// 시차. (x 배, y 기준 높이, z 높이를 컨트롤 텍스처 B 에서 읽으면 1)\nuniform vec3 parallaxSettings;\n"),
	("emissionAnimation", "uniform sampler2D emissiveTexture;\n", "uniform sampler2D emissiveTexture;\n// 빛남 애니메이션. (x, y 초당 UV 흐름, z 초당 돌림 라디안, w 왕복이면 1)\nuniform vec4 emissionAnimation;\n// 시간 색 바꿈. (rgb sRGB 색, a 초당 라디안, 끄면 흰색)\nuniform vec4 emissionColorShift;\n// 시점 색 바꿈. (rgb sRGB 색, a 몫)\nuniform vec4 emissionViewShift;\n"),
	("dissolve", "uniform sampler2D controlTexture;\n", concat!("uniform sampler2D controlTexture;\n", dissolve_fragment_glsl_source!())),
	("characterShadow", "in vec4 lightSpacePosition;\n", "#define TOON_CHARACTER_SHADOW\nin vec4 lightSpacePosition;\n"),
	("shadowExtinction", "in vec4 lightSpacePosition;\n", "#define TOON_SHADOW_EXTINCTION\nin vec4 lightSpacePosition;\n"),
	("shadowExtinction", "uniform sampler2DShadow shadowTexture;\n", "uniform highp sampler2D shadowTexture;\n"),
	(TOON_SHADOW_REGION_FEATURE, SUN_SHADOW_CHUNK, SHADOW_REGION_GLSL),
	("rimShade", "uniform vec4 shadeRimLight;\n", "uniform vec4 shadeRimLight;\n// 림 그늘. (rgb 선형 색, a 세기)\nuniform vec4 rimShadeColor;\n// 림 그늘 꼴. (x 범위, y 흐림, z 프레넬 거듭제곱, w 노멀 맵 세기)\nuniform vec4 rimShadeShape;\n"),
	("backlight", "uniform vec4 shadeRimLight;\n", "uniform vec4 shadeRimLight;\n// 역광 색. (선형)\nuniform vec3 backlightColor;\n// 역광 꼴. (x 범위, y 흐림, z 지향성, w 시선 방향의 영향도)\nuniform vec4 backlightShape;\n// 역광 고르기. (x 그림자 받기, y 뒷면에서 끔, 켜면 1)\nuniform vec2 backlightOptions;\n"),
	("lightProbeDiffuse", "uniform vec3 skyColor;\nuniform vec3 groundColor;\n", concat!("uniform vec3 skyColor;\nuniform vec3 groundColor;\n", light_probe_irradiance_glsl!())),
	("lightmapDiffuse", "uniform vec3 skyColor;\nuniform vec3 groundColor;\n", concat!("uniform vec3 skyColor;\nuniform vec3 groundColor;\n", lightmap_head_glsl!(), lightmap_bilinear_glsl!(), lightmap_plain_glsl!())),
	("lightmapDirection", lightmap_plain_glsl!(), lightmap_direction_glsl!()),
	("environmentDiffuse", "uniform vec3 skyColor;\nuniform vec3 groundColor;\n", concat!("uniform vec3 skyColor;\nuniform vec3 groundColor;\n", environment_irradiance_glsl!())),
	("ambientOcclusionColor", "float readAmbientOcclusion() {\n", concat!(ambient_occlusion_color_glsl!(), "// 이 화소의 바탕색. (선형, 틴트 뒤, 다중 반사가 읽는다)\nvec3 occlusionAlbedo = vec3(0.0);\nfloat readAmbientOcclusion() {\n")),
	("surfaceCoverage", "uniform sampler2D baseColorTexture;\n", "uniform sampler2D baseColorTexture;\n// 바탕 텍스처의 알파를 읽지 않으면 1. (glTF OPAQUE)\nuniform float textureAlphaIgnored;\n"),
	("uvMotion", "uniform sampler2D baseColorTexture;\n", concat!("uniform sampler2D baseColorTexture;\n", uv_motion_glsl_source!())),
	("rimLift", "uniform vec2 rimShape;\n", "uniform vec2 rimShape;\n// 림 들기. (1 - N.V 에 더한다)\nuniform float rimLift;\n"),
];

//==============================================================================
/// 넣을 더하는 갈래 고르기. (원본 readActiveAddedFeatures, 켤 갈래 가운데 지울 갈래에 없고 기대는 갈래가 들어가는 것, 소스 짓기와 샘플러 셈이 같이 쓴다)
/// - ambientOcclusionColor 는 모서리 어둠 몸에만 넣는다. (compose_toon_base_program_sources 가 가른다)
/// - rampRows 는 램프 텍스처 갈래(rampTexture)를 지우지 않은 몸에만, rampRowControl 은 rampRows 가 들어가는 몸에만 넣는다. (기대는 글이 없으면 셈이 없어 넣지 않는다)
/// - matcapTransform 과 matcapNormalTexture 는 매트캡 갈래(matcap)를 지우지 않은 몸에만 넣는다.
/// - characterShadow 와 shadowExtinction 은 그림자 갈래(shadow)를 지우지 않은 몸에만 넣는다.
/// - rimLift 는 림 갈래(rim)를 지우지 않은 몸에만 넣는다.
//==============================================================================
fn read_active_added_features<'a>(enabled_features: &[&'a str], disabled_features: &[&str]) -> Vec<&'a str> {
	let is_ramp_rows_active = enabled_features.contains(&"rampRows") && !disabled_features.contains(&"rampRows") && !disabled_features.contains(&"rampTexture");
	let is_matcap_active = !disabled_features.contains(&"matcap");
	let is_shadow_active = !disabled_features.contains(&"shadow");
	let is_rim_active = !disabled_features.contains(&"rim");
	// lightmapDiffuse, lightProbeDiffuse, environmentDiffuse 는 같은 바탕빛 자리라 함께 켜면 앞의 것만 넣는다. lightmapDirection 은 lightmapDiffuse 가 들어가는 몸에만 넣는다.
	let is_lightmap_active = enabled_features.contains(&"lightmapDiffuse") && !disabled_features.contains(&"lightmapDiffuse");
	let is_light_probe_active = enabled_features.contains(&"lightProbeDiffuse") && !disabled_features.contains(&"lightProbeDiffuse");
	enabled_features.iter().copied().filter(|feature| !disabled_features.contains(feature) && (*feature != "rimLift" || is_rim_active) && (*feature != "environmentDiffuse" || (!is_light_probe_active && !is_lightmap_active)) && (*feature != "lightProbeDiffuse" || !is_lightmap_active) && (*feature != "lightmapDirection" || is_lightmap_active) && ((*feature != "rampRows" && *feature != "rampRowControl") || is_ramp_rows_active) && ((*feature != "matcapTransform" && *feature != "matcapNormalTexture") || is_matcap_active) && ((*feature != "characterShadow" && *feature != "shadowExtinction") || is_shadow_active)).collect()
}

//==============================================================================
/// 몸 조각 셰이더 글에 더하는 갈래 넣기. (원본 insertAddedFeatures, 표의 차례, 켠 갈래의 닻 글을 바꾼다, 본문은 TOON_ADDED_FEATURE_GLSL_TABLE, 머리는 TOON_ADDED_FEATURE_HEAD_GLSL_TABLE)
///
/// # Panics
/// 닻 글이 하나가 아니면 패닉한다. (원본은 던진다, 툰 몸 글에는 늘 하나다)
//==============================================================================
fn insert_added_features(fragment_body: &str, enabled_features: &[&str], glsl_table: &[(&str, &str, &str)]) -> String {
	let mut body = String::from(fragment_body);
	for (feature, anchor, glsl) in glsl_table.iter() {
		if !enabled_features.contains(feature) {
			continue;
		}
		if body.matches(anchor).count() != 1 {
			panic!("toon fragment shader has no single anchor for the feature: {}", feature);
		}
		body = body.replacen(anchor, glsl, 1);
	}
	body
}

//==============================================================================
/// 바깥선 셰이더 글에 바깥선 갈래 넣기. (원본 insertOutlineFeatures, 켤 갈래가 없으면 그대로, TOON_OUTLINE_FEATURE_LIST 의 이름)
/// - 갈래가 하나라도 켜지면 블록 칸(outlineBlock)을, 색 텍스처나 바탕색 섞기가 켜지면 텍스처 좌표(outlineSurfaceUv)와 선 색 셈(outlineLineColor)을 같이 넣는다.
///
/// # 돌려줌
/// (정점 셰이더 몸통, 조각 셰이더) 갈래를 넣은 글.
//==============================================================================
fn insert_outline_features(vertex_body: &str, fragment_shader: &str, outline_features: &[&str]) -> (String, String) {
	if outline_features.is_empty() {
		return (String::from(vertex_body), String::from(fragment_shader));
	}
	let mut feature_list = vec!["outlineBlock"];
	feature_list.extend_from_slice(outline_features);
	if outline_features.contains(&"outlineColorTexture") || outline_features.contains(&"outlineBaseColor") {
		feature_list.push("outlineSurfaceUv");
		feature_list.push("outlineLineColor");
	}
	if outline_features.contains(&"uvMotion") {
		let motion_feature_table: [(&str, &[&str]); 3] = [("outlineWidthTexture", &["outlineWidthUvMotion"]), ("outlineColorTexture", &["outlineSurfaceUvMotion", "outlineColorUvMotion"]), ("outlineBaseColor", &["outlineSurfaceUvMotion", "outlineBaseUvMotion"])];
		for (feature, motion_features) in motion_feature_table {
			if outline_features.contains(&feature) {
				feature_list.extend_from_slice(motion_features);
			}
		}
	}
	(insert_added_features(vertex_body, &feature_list, &TOON_OUTLINE_VERTEX_GLSL_TABLE), insert_added_features(fragment_shader, &feature_list, &TOON_OUTLINE_FRAGMENT_GLSL_TABLE))
}

//==============================================================================
/// 그리기 꼴의 lod_fade 풀기. (원본 readLodFade, LodGroup::get_level_fade 의 값, 유한한 수가 아니면 1, -1 ~ 1 로 자른다)
//==============================================================================
pub(crate) fn read_lod_fade(lod_fade: f64) -> f64 {
	if !lod_fade.is_finite() {
		return 1.0;
	}
	lod_fade.clamp(-1.0, 1.0)
}

//==============================================================================
/// 세 프로그램과 알파 시험 그림자 깊이의 소스와 어트리뷰트 자리. (compose_toon_program_sources 의 결과)
///
/// # 예제
/// 머티리얼 조각과 사용자 인스턴스 어트리뷰트가 든 소스 짓기
/// ```rust
/// use vanilla::{compose_toon_program_sources, ColorSpace, ToonInstanceLayout, ToonMaterial, ToonMaterialChunks};
///
/// let material = ToonMaterial::new(ToonMaterialChunks {
/// 	name: String::from("pulse"),
/// 	uniform_chunk: String::from("uniform float pulse;\n"),
/// 	surface_chunk: String::from("void applySurface(inout ToonSurface surface) {\n\tsurface.emission += vec3(pulse);\n}\n"),
/// 	..ToonMaterialChunks::default()
/// });
/// let instance_layout = ToonInstanceLayout::new(&[("instanceOffset", 3)]).unwrap();
/// let sources = compose_toon_program_sources(Some(&material), Some(&instance_layout), false, ColorSpace::Gamma, &[], false);
/// assert!(sources.solid_fragment_shader.contains("uniform float pulse;"));
/// let linear_sources = compose_toon_program_sources(Some(&material), Some(&instance_layout), true, ColorSpace::Linear, &[], false);
/// assert!(linear_sources.solid_fragment_shader.starts_with("#version 300 es\n#define VANILLA_COLOR_SPACE_LINEAR 1\n#define TOON_AMBIENT_OCCLUSION\n"));
/// assert!(sources.solid_vertex_shader.contains("in vec3 instanceOffset;"));
/// assert!(sources.attribute_locations.iter().any(|(name, _)| name == "instanceOffset"));
/// ```
//==============================================================================
#[derive(Clone, Debug)]
pub struct ToonProgramSources {
	/// 몸 정점 셰이더.
	pub solid_vertex_shader: String,
	/// 몸 조각 셰이더.
	pub solid_fragment_shader: String,
	/// 바깥선 껍데기 정점 셰이더.
	pub outline_vertex_shader: String,
	/// 바깥선 껍데기 조각 셰이더.
	pub outline_fragment_shader: String,
	/// 그림자 깊이 정점 셰이더.
	pub depth_vertex_shader: String,
	/// 그림자 깊이 조각 셰이더.
	pub depth_fragment_shader: String,
	/// 알파 시험 그림자 깊이 정점 셰이더. (alpha_cutoff 를 준 그리기의 그림자 깊이)
	pub depth_alpha_test_vertex_shader: String,
	/// 알파 시험 그림자 깊이 조각 셰이더.
	pub depth_alpha_test_fragment_shader: String,
	/// 어트리뷰트 이름과 자리. (TOON_ATTRIBUTE_LOCATIONS 에 인스턴스 꼴의 사용자 어트리뷰트를 더한 것)
	pub attribute_locations: Vec<(String, u32)>,
}

//==============================================================================
/// 머티리얼과 인스턴스 꼴로 세 프로그램의 소스 짓기. (둘 다 None 이면 기본 프로그램)
///
/// # 인자
/// - `material`: 셰이더 조각을 끼울 머티리얼. (None 이면 빈 조각)
/// - `instance_layout`: 사용자 어트리뷰트를 선언할 인스턴스 꼴. (None 이면 없음)
/// - `is_ambient_occlusion`: 몸 조각 셰이더에 TOON_AMBIENT_OCCLUSION 을 정의해 모서리 어둠 텍스처를 바탕빛에 곱할지. (원본 기본 false)
/// - `color_space`: 색 공간. (원본 기본은 엔진의 색 공간, Linear 면 소스마다 #define VANILLA_COLOR_SPACE_LINEAR 1 이 들어간다)
/// - `disabled_features`: 몸 조각 셰이더에서 컴파일 때 지울 기능 갈래. (baseTexture, emissiveTexture, decalTexture, matcap, angelRing, rampTexture, shadeStops, rim, shadeRim, shadow, intensityLimit, normalMap, boxProjection, maskTexture, shadeColorTexture, faceShadowTexture, hairHighlight, hairShiftTexture, pointSpot, pointDecay, pointRange, alphaTest, pointLights, specular 가운데, 원본 기본은 없음, 지운 갈래를 그리기 때 켜면 그 갈래는 그려지지 않는다. 렌더러는 그리기가 쓰지 않는 갈래를 스스로 알아 넘긴다)
/// - `is_morphed`: 세 정점 셰이더에 모프 타깃(TOON_MORPH_GLSL)을 넣을지. (원본 기본 false 면 소스가 모프를 넣기 전과 바이트까지 같다, 렌더러는 모프 가중치를 쓰는 그리기만 참으로 짓는다)
///
/// # 돌려줌
/// 세 프로그램의 소스와 어트리뷰트 자리. (ToonProgramSources)
///
/// # Panics
/// disabled_features 에 모르는 이름이 있으면 패닉한다. (원본은 던진다)
//==============================================================================
pub fn compose_toon_program_sources(material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, disabled_features: &[&str], is_morphed: bool) -> ToonProgramSources {
	compose_toon_base_program_sources(material.map(|material| material.get_material_base()), instance_layout, is_ambient_occlusion, color_space, disabled_features, is_morphed, false, &[], &[], &[])
}

//==============================================================================
/// LOD 교차 페이드 디더를 고르며 세 프로그램의 소스 짓기. (원본 composeToonProgramSources 의 마지막 인자 isLodFaded 를 준 것, 나머지 인자는 compose_toon_program_sources 와 같다)
///
/// # 인자
/// - `material`: 셰이더 조각을 끼울 머티리얼. (None 이면 빈 조각)
/// - `instance_layout`: 사용자 어트리뷰트를 선언할 인스턴스 꼴. (None 이면 없음)
/// - `is_ambient_occlusion`: 몸 조각 셰이더에 TOON_AMBIENT_OCCLUSION 을 정의해 모서리 어둠 텍스처를 바탕빛에 곱할지. (원본 기본 false)
/// - `color_space`: 색 공간. (원본 기본은 엔진의 색 공간, Linear 면 소스마다 #define VANILLA_COLOR_SPACE_LINEAR 1 이 들어간다)
/// - `disabled_features`: 몸 조각 셰이더에서 컴파일 때 지울 기능 갈래. (baseTexture, emissiveTexture, decalTexture, matcap, angelRing, rampTexture, shadeStops, rim, shadeRim, shadow, intensityLimit, normalMap, boxProjection, maskTexture, shadeColorTexture, faceShadowTexture, hairHighlight, hairShiftTexture, pointSpot, pointDecay, pointRange, alphaTest, pointLights, specular 가운데, 원본 기본은 없음, 지운 갈래를 그리기 때 켜면 그 갈래는 그려지지 않는다. 렌더러는 그리기가 쓰지 않는 갈래를 스스로 알아 넘긴다)
/// - `is_morphed`: 세 정점 셰이더에 모프 타깃(TOON_MORPH_GLSL)을 넣을지. (원본 기본 false 면 소스가 모프를 넣기 전과 바이트까지 같다, 렌더러는 모프 가중치를 쓰는 그리기만 참으로 짓는다)
/// - `is_lod_faded`: 조각 셰이더 넷(몸, 바깥선, 그림자 깊이, 알파 시험 그림자 깊이)에 LOD 교차 페이드 디더를 넣을지. (false 면 compose_toon_program_sources 와 바이트까지 같다, 렌더러는 꼴의 lod_fade 가 1 보다 작은 그리기만 참으로 짓는다)
///
/// # 돌려줌
/// 세 프로그램의 소스와 어트리뷰트 자리. (ToonProgramSources)
///
/// # 예제
/// ```rust
/// use vanilla::{compose_toon_program_sources, compose_toon_program_sources_with_lod_fade, ColorSpace};
///
/// let plain = compose_toon_program_sources(None, None, false, ColorSpace::Gamma, &[], false);
/// let same = compose_toon_program_sources_with_lod_fade(None, None, false, ColorSpace::Gamma, &[], false, false);
/// assert_eq!(plain.solid_fragment_shader, same.solid_fragment_shader);
/// let faded = compose_toon_program_sources_with_lod_fade(None, None, false, ColorSpace::Gamma, &[], false, true);
/// assert_ne!(plain.solid_fragment_shader, faded.solid_fragment_shader);
/// ```
///
/// # Panics
/// disabled_features 에 모르는 이름이 있으면 패닉한다. (원본은 던진다)
//==============================================================================
pub fn compose_toon_program_sources_with_lod_fade(material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, disabled_features: &[&str], is_morphed: bool, is_lod_faded: bool) -> ToonProgramSources {
	compose_toon_base_program_sources(material.map(|material| material.get_material_base()), instance_layout, is_ambient_occlusion, color_space, disabled_features, is_morphed, is_lod_faded, &[], &[], &[])
}

//==============================================================================
/// 더하는 갈래를 넣어 세 프로그램의 소스 짓기. (원본 composeToonProgramSources 의 마지막 인자 enabledFeatures 를 준 것, 나머지 인자는 compose_toon_program_sources_with_lod_fade 와 같다)
///
/// # 인자
/// - `material`: 셰이더 조각을 끼울 머티리얼. (None 이면 빈 조각)
/// - `instance_layout`: 사용자 어트리뷰트를 선언할 인스턴스 꼴. (None 이면 없음)
/// - `is_ambient_occlusion`: 몸 조각 셰이더에 TOON_AMBIENT_OCCLUSION 을 정의해 모서리 어둠 텍스처를 바탕빛에 곱할지. (원본 기본 false)
/// - `color_space`: 색 공간. (원본 기본은 엔진의 색 공간, Linear 면 소스마다 #define VANILLA_COLOR_SPACE_LINEAR 1 이 들어간다)
/// - `disabled_features`: 몸 조각 셰이더에서 컴파일 때 지울 기능 갈래. (baseTexture, emissiveTexture, decalTexture, matcap, angelRing, rampTexture, shadeStops, rim, shadeRim, shadow, intensityLimit, normalMap, boxProjection, maskTexture, shadeColorTexture, faceShadowTexture, hairHighlight, hairShiftTexture, pointSpot, pointDecay, pointRange, alphaTest, pointLights, specular 가운데, 원본 기본은 없음, 지운 갈래를 그리기 때 켜면 그 갈래는 그려지지 않는다. 렌더러는 그리기가 쓰지 않는 갈래를 스스로 알아 넘긴다)
/// - `is_morphed`: 세 정점 셰이더에 모프 타깃(TOON_MORPH_GLSL)을 넣을지. (원본 기본 false 면 소스가 모프를 넣기 전과 바이트까지 같다, 렌더러는 모프 가중치를 쓰는 그리기만 참으로 짓는다)
/// - `is_lod_faded`: 조각 셰이더 넷(몸, 바깥선, 그림자 깊이, 알파 시험 그림자 깊이)에 LOD 교차 페이드 디더를 넣을지. (false 면 compose_toon_program_sources 와 바이트까지 같다, 렌더러는 꼴의 lod_fade 가 1 보다 작은 그리기만 참으로 짓는다)
/// - `enabled_features`: 몸 조각 셰이더에 넣을 더하는 갈래. (shadeGrade, maximumBrightness, vertexShade, sunOverride, rampRowControl, matcapTransform, matcapNormalTexture, hatching, parallax, emissionAnimation, dissolve, uvMotion, rampRows, specularRamp, rimShade, backlight, ambientOcclusionColor, rimLift 가운데, 비었으면 compose_toon_program_sources_with_lod_fade 와 바이트까지 같다, 렌더러는 그 갈래의 꼴을 켠 그리기만 넣는다, disabled_features 에도 있으면 넣지 않는다, rampRows 는 rampTexture 를 지우지 않을 때만, rampRowControl 은 rampRows 가 들어갈 때만, matcapTransform 과 matcapNormalTexture 는 matcap 을 지우지 않을 때만 넣는다)
///
/// # 돌려줌
/// 세 프로그램의 소스와 어트리뷰트 자리. (ToonProgramSources)
///
/// # 예제
/// ```rust
/// use vanilla::{compose_toon_program_sources, compose_toon_program_sources_with_enabled_features, ColorSpace};
///
/// let plain = compose_toon_program_sources(None, None, false, ColorSpace::Gamma, &[], false);
/// let same = compose_toon_program_sources_with_enabled_features(None, None, false, ColorSpace::Gamma, &[], false, false, &[]);
/// assert_eq!(plain.solid_fragment_shader, same.solid_fragment_shader);
/// let capped = compose_toon_program_sources_with_enabled_features(None, None, false, ColorSpace::Gamma, &[], false, false, &["maximumBrightness"]);
/// assert!(capped.solid_fragment_shader.contains("albedo * hairHighlightSettings.w"));
/// assert_eq!(plain.outline_fragment_shader, capped.outline_fragment_shader);
/// ```
///
/// # Panics
/// disabled_features 나 enabled_features 에 모르는 이름이 있으면 패닉한다. (원본은 던진다)
//==============================================================================
pub fn compose_toon_program_sources_with_enabled_features(material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, disabled_features: &[&str], is_morphed: bool, is_lod_faded: bool, enabled_features: &[&str]) -> ToonProgramSources {
	compose_toon_base_program_sources(material.map(|material| material.get_material_base()), instance_layout, is_ambient_occlusion, color_space, disabled_features, is_morphed, is_lod_faded, enabled_features, &[], &[])
}

//==============================================================================
/// 머티리얼과 인스턴스 꼴로 세 프로그램의 소스 짓기에 바깥선 갈래 넣기. (원본 composeToonProgramSources 의 outlineFeatures 인자, 그 밖은 compose_toon_program_sources_with_enabled_features 와 같다)
///
/// # 인자
/// - `material`: 머티리얼. (None 이면 기본 툰)
/// - `instance_layout`: 인스턴스 꼴. (None 이면 인스턴스 없음)
/// - `is_ambient_occlusion`: 모서리 어둠 꼴의 몸 조각 셰이더로 지을지.
/// - `color_space`: 셰이더의 색 공간.
/// - `disabled_features`: 몸 조각 셰이더에서 지울 갈래. (compose_toon_program_sources 와 같은 이름)
/// - `is_morphed`: 정점 셰이더에 모프 타깃을 넣을지.
/// - `is_lod_faded`: 조각 셰이더에 LOD 교차 페이드 디더 버리기를 넣을지.
/// - `enabled_features`: 몸 조각 셰이더에 넣을 더하는 갈래. (compose_toon_program_sources_with_enabled_features 와 같은 이름)
/// - `outline_features`: 바깥선 셰이더에 넣을 바깥선 갈래. (outlineWidthTexture, outlineColorTexture, outlineBaseColor, dissolve, outlineVertexDepth, uvMotion 가운데, 비었으면 compose_toon_program_sources_with_enabled_features 와 바이트까지 같다, 렌더러는 그 꼴을 켠 그리기만 넣는다, 몸과 그림자 깊이 소스는 바뀌지 않는다)
///   outlineWidthTexture 는 ToonDrawOptions 의 outline_width_texture, outlineColorTexture 는 outline_color_texture, outlineBaseColor 는 0 보다 큰 outline_base_color_blend, outlineVertexDepth 는 0 이 아닌 outline_vertex_depth_scale 과 껍데기 깊이 밀기가 있는 모형의 그리기다.
///
/// # 돌려줌
/// 세 프로그램의 소스와 어트리뷰트 자리. (ToonProgramSources)
///
/// # 예제
/// ```rust
/// use vanilla::{compose_toon_program_sources_with_enabled_features, compose_toon_program_sources_with_outline_features, ColorSpace};
///
/// let plain = compose_toon_program_sources_with_enabled_features(None, None, false, ColorSpace::Gamma, &[], false, false, &[]);
/// let same = compose_toon_program_sources_with_outline_features(None, None, false, ColorSpace::Gamma, &[], false, false, &[], &[]);
/// assert_eq!(plain.outline_vertex_shader, same.outline_vertex_shader);
/// let textured = compose_toon_program_sources_with_outline_features(None, None, false, ColorSpace::Gamma, &[], false, false, &[], &["outlineWidthTexture"]);
/// assert!(textured.outline_vertex_shader.contains("uniform sampler2D outlineWidthTexture;"));
/// assert_eq!(plain.solid_fragment_shader, textured.solid_fragment_shader);
/// ```
///
/// # Panics
/// disabled_features, enabled_features, outline_features 에 모르는 이름이 있으면 패닉한다. (원본은 던진다)
//==============================================================================
#[allow(clippy::too_many_arguments)]
pub fn compose_toon_program_sources_with_outline_features(material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, disabled_features: &[&str], is_morphed: bool, is_lod_faded: bool, enabled_features: &[&str], outline_features: &[&str]) -> ToonProgramSources {
	compose_toon_base_program_sources(material.map(|material| material.get_material_base()), instance_layout, is_ambient_occlusion, color_space, disabled_features, is_morphed, is_lod_faded, enabled_features, outline_features, &[])
}

//==============================================================================
/// 머티리얼과 인스턴스 꼴로 세 프로그램의 소스 짓기에 그림자 깊이 갈래 넣기. (원본 composeToonProgramSources 의 depthFeatures 인자, 그 밖은 compose_toon_program_sources_with_outline_features 와 같다)
///
/// # 인자
/// - `material`: 머티리얼. (None 이면 기본 툰)
/// - `instance_layout`: 인스턴스 꼴. (None 이면 인스턴스 없음)
/// - `is_ambient_occlusion`: 모서리 어둠 꼴의 몸 조각 셰이더로 지을지.
/// - `color_space`: 셰이더의 색 공간.
/// - `disabled_features`: 몸 조각 셰이더에서 지울 갈래. (compose_toon_program_sources 와 같은 이름)
/// - `is_morphed`: 정점 셰이더에 모프 타깃을 넣을지.
/// - `is_lod_faded`: 조각 셰이더에 LOD 교차 페이드 디더 버리기를 넣을지.
/// - `enabled_features`: 몸 조각 셰이더에 넣을 더하는 갈래. (compose_toon_program_sources_with_enabled_features 와 같은 이름)
/// - `outline_features`: 바깥선 셰이더에 넣을 바깥선 갈래. (compose_toon_program_sources_with_outline_features 와 같은 이름)
/// - `depth_features`: 그림자 깊이 셰이더 둘에 넣을 갈래. (dissolve 와 uvMotion, 비었으면 compose_toon_program_sources_with_outline_features 와 바이트까지 같다, 렌더러는 그 꼴을 켠 그리기만 넣는다, uvMotion 은 알파 시험 그림자 깊이에만 들어간다)
///
/// # 돌려줌
/// 세 프로그램의 소스와 어트리뷰트 자리. (ToonProgramSources)
///
/// # 예제
/// ```rust
/// use vanilla::{compose_toon_program_sources, compose_toon_program_sources_with_depth_features, ColorSpace};
///
/// let plain = compose_toon_program_sources(None, None, false, ColorSpace::Gamma, &[], false);
/// let dissolved = compose_toon_program_sources_with_depth_features(None, None, false, ColorSpace::Gamma, &[], false, false, &[], &[], &["dissolve"]);
/// assert!(!plain.depth_fragment_shader.contains("discard") && dissolved.depth_fragment_shader.contains("discard"));
/// assert_eq!(plain.solid_fragment_shader, dissolved.solid_fragment_shader);
/// ```
///
/// # Panics
/// disabled_features, enabled_features, outline_features, depth_features 에 모르는 이름이 있으면 패닉한다. (원본은 던진다)
//==============================================================================
#[allow(clippy::too_many_arguments)]
pub fn compose_toon_program_sources_with_depth_features(material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, disabled_features: &[&str], is_morphed: bool, is_lod_faded: bool, enabled_features: &[&str], outline_features: &[&str], depth_features: &[&str]) -> ToonProgramSources {
	compose_toon_base_program_sources(material.map(|material| material.get_material_base()), instance_layout, is_ambient_occlusion, color_space, disabled_features, is_morphed, is_lod_faded, enabled_features, outline_features, depth_features)
}

//==============================================================================
/// 툰 프로그램 소스 짓기의 몸. (재질 바탕의 셰이더 조각으로, compose_toon_program_sources 와 툰 셰이더가 같이 쓴다)
//==============================================================================
#[allow(clippy::too_many_arguments)]
fn compose_toon_base_program_sources(material: Option<&MaterialBase>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, disabled_features: &[&str], is_morphed: bool, is_lod_faded: bool, enabled_features: &[&str], outline_features: &[&str], depth_features: &[&str]) -> ToonProgramSources {
	for feature in depth_features {
		if !TOON_DEPTH_FEATURE_LIST.contains(feature) {
			panic!("unknown toon shader depth feature: {}", feature);
		}
	}
	for feature in outline_features {
		if !TOON_OUTLINE_FEATURE_LIST.contains(feature) {
			panic!("unknown toon shader outline feature: {}", feature);
		}
	}
	let mut fragment_defines = String::from(if is_ambient_occlusion { "#define TOON_AMBIENT_OCCLUSION\n" } else { "" });
	for feature in enabled_features {
		if !TOON_ADDED_FEATURE_LIST.contains(feature) {
			panic!("unknown toon shader added feature: {}", feature);
		}
	}
	for feature in disabled_features {
		// 더하는 갈래는 지울 글이 없다. (켜지 않으면 들어가지 않는다)
		if TOON_ADDED_FEATURE_LIST.contains(feature) {
			continue;
		}
		let Some((_, define_name)) = TOON_FEATURE_DEFINE_TABLE.iter().find(|(name, _)| name == feature) else {
			panic!("unknown toon shader feature: {}", feature);
		};
		fragment_defines.push_str(&format!("#define {}\n", define_name));
	}
	let vertex_chunk = read_material_chunk(material.map(|material| material.get_vertex_chunk()), DEFAULT_VERTEX_CHUNK);
	// 표면의 자리와 UV 와 노멀은 전역 변수로 올린다. (조각이 표면을 베껴 쓰면 구조체 그대로, surfacefield.rs)
	let material_chunks = [
		read_material_chunk(material.map(|material| material.get_uniform_chunk()), ""),
		read_material_chunk(material.map(|material| material.get_surface_chunk()), DEFAULT_SURFACE_CHUNK),
		read_material_chunk(material.map(|material| material.get_light_chunk()), DEFAULT_LIGHT_CHUNK),
	];
	let exact_chunks = rewrite_surface_chunks(&material_chunks, "ToonSurface", "ToonLighting");
	let is_surface_lifted = exact_chunks.is_some();
	let [uniform_chunk, surface_chunk, light_chunk] = exact_chunks.unwrap_or(material_chunks);
	let read_surface_fragment = |fragment_shader: String| -> String { if is_surface_lifted { lift_surface_fields(&fragment_shader, "ToonSurface") } else { fragment_shader } };
	let instance_chunk = instance_layout.map(|instance_layout| instance_layout.read_declaration_source()).unwrap_or_default();
	let vertex_struct_chunk = if is_morphed { format!("{}{}", TOON_MORPH_GLSL, MORPH_VERTEX_STRUCT_CHUNK) } else { String::from(VERTEX_STRUCT_CHUNK) };
	let vertex_struct_chunk = insert_instance_matrix(vertex_struct_chunk, instance_layout, INSTANCE_MATRIX_HEAD_ANCHOR, INSTANCE_MATRIX_TEXT, INSTANCE_MATRIX_POSITION);
	let vertex_head = format!("{}{}{}{}{}{}", VERTEX_HEAD_CHUNK, FRAME_BLOCK_CHUNK, VERTEX_COMMON_CHUNK, instance_chunk, vertex_struct_chunk, vertex_chunk);
	let mut attribute_locations: Vec<(String, u32)> = TOON_ATTRIBUTE_LOCATIONS.iter().map(|(name, location)| (String::from(*name), *location)).collect();
	if let Some(instance_layout) = instance_layout {
		for attribute in instance_layout.get_attributes() {
			if let Some(location) = attribute.location {
				attribute_locations.push((attribute.name.clone(), location));
			}
		}
	}
	// 더하는 갈래는 켠 것만 몸 머리와 본문에 넣는다. (없으면 머리와 본문 그대로)
	let added_features: Vec<&str> = read_active_added_features(enabled_features, disabled_features).into_iter().filter(|feature| *feature != "ambientOcclusionColor" || is_ambient_occlusion).collect();
	let mut head_features = added_features.clone();
	if added_features.contains(&"characterShadow") || added_features.contains(&"shadowExtinction") {
		head_features.push(TOON_SHADOW_REGION_FEATURE);
	}
	let solid_fragment_head_source = if added_features.is_empty() { String::from(SOLID_FRAGMENT_HEAD) } else { insert_added_features(SOLID_FRAGMENT_HEAD, &head_features, &TOON_ADDED_FEATURE_HEAD_GLSL_TABLE) };
	let solid_fragment_head = if !fragment_defines.is_empty() { solid_fragment_head_source.replacen("#version 300 es\n", &format!("#version 300 es\n{}", fragment_defines), 1) } else { solid_fragment_head_source };
	// LOD 교차 페이드 칸은 조각 셰이더 넷에 디더를 넣는다. (아니면 넣기 전과 같은 글)
	let read_fragment = |fragment_shader: String| -> String {
		insert_instance_fade(if is_lod_faded { insert_lod_fade_dither(&fragment_shader) } else { fragment_shader }, instance_layout)
	};
	let added_fragment_body = if added_features.is_empty() { String::from(SOLID_FRAGMENT_BODY) } else { insert_added_features(SOLID_FRAGMENT_BODY, &added_features, &TOON_ADDED_FEATURE_GLSL_TABLE) };
	// 뒷면을 그리는 몸은 모형 노멀을 읽는 자리마다 보이는 쪽으로 뒤집는다. (다른 갈래가 더한 자리까지)
	let solid_fragment_body = if added_features.contains(&"surfaceCoverage") { added_fragment_body.replace("normalize(worldNormal)", "normalize(gl_FrontFacing ? worldNormal : -worldNormal)") } else { added_fragment_body };
	// 바깥선 갈래는 켠 것만 바깥선 두 셰이더에 넣는다. (목록 차례로, 없으면 그대로)
	let active_outline_features: Vec<&str> = TOON_OUTLINE_FEATURE_LIST.iter().copied().filter(|feature| outline_features.contains(feature)).collect();
	let (outline_vertex_body, outline_fragment_shader) = insert_outline_features(OUTLINE_VERTEX_BODY, OUTLINE_FRAGMENT_SHADER, &active_outline_features);
	// 디졸브는 몸 정점 셰이더에도 모형의 처음 자리를 넘기는 글을 넣는다. (없으면 그대로)
	let dissolve_vertex_body = insert_added_features(SOLID_VERTEX_BODY, &added_features, &[TOON_DISSOLVE_VERTEX_GLSL]);
	// 캐릭터 그림자 칸은 몸 정점 셰이더에 그 칸의 자리를 내는 글을 넣는다. (없으면 그대로)
	let solid_vertex_body = insert_added_features(&dissolve_vertex_body, &added_features, &TOON_CHARACTER_SHADOW_VERTEX_GLSL_TABLE);
	// 그림자 깊이 갈래는 켠 것만 그림자 깊이와 알파 시험 그림자 깊이에 넣는다. (없으면 그대로)
	let read_depth_vertex_body = |vertex_body: &str| insert_added_features(vertex_body, depth_features, &TOON_DEPTH_VERTEX_GLSL_TABLE);
	let read_depth_fragment = |fragment_shader: &str, features: &[&str]| insert_added_features(fragment_shader, features, &TOON_DEPTH_FRAGMENT_GLSL_TABLE);
	let plain_depth_features: Vec<&str> = depth_features.iter().copied().filter(|feature| *feature != "uvMotion").collect();
	ToonProgramSources {
		solid_vertex_shader: add_color_space_define(&format!("{}{}", vertex_head, solid_vertex_body), color_space),
		solid_fragment_shader: add_color_space_define(&read_fragment(read_surface_fragment(format!("{}{}{}{}{}", solid_fragment_head, uniform_chunk, surface_chunk, light_chunk, solid_fragment_body))), color_space),
		outline_vertex_shader: add_color_space_define(&format!("{}{}", vertex_head, outline_vertex_body), color_space),
		outline_fragment_shader: add_color_space_define(&read_fragment(outline_fragment_shader), color_space),
		depth_vertex_shader: add_color_space_define(&format!("{}{}", vertex_head, read_depth_vertex_body(DEPTH_VERTEX_BODY)), color_space),
		depth_fragment_shader: add_color_space_define(&read_fragment(read_depth_fragment(DEPTH_FRAGMENT_SHADER, &plain_depth_features)), color_space),
		depth_alpha_test_vertex_shader: add_color_space_define(&format!("{}{}", vertex_head, read_depth_vertex_body(DEPTH_ALPHA_TEST_VERTEX_BODY)), color_space),
		depth_alpha_test_fragment_shader: add_color_space_define(&read_fragment(read_depth_fragment(DEPTH_ALPHA_TEST_FRAGMENT_SHADER, depth_features)), color_space),
		attribute_locations,
	}
}

//==============================================================================
/// 가짜 그림자와 화면 공간 앞머리 그림자의 소스 짓기. (원본 composeDepthOverlaySources, 그림자 깊이의 두 셰이더에 자리와 색을 넣는다)
/// - LOD 교차 페이드 디더는 조각 셰이더의 main 앞에 이미 들어 있어 그대로 두고 색만 맨 끝에 넣는다.
/// - 툰 셰이더의 그림자 깊이와 메시 꼴 셰이더(meshshaders.rs)의 그림자 깊이가 같은 닻을 지녀 둘 다 받는다.
///
/// # 인자
/// - `depth_vertex_shader`, `depth_fragment_shader`: 그림자 깊이나 알파 시험 그림자 깊이의 두 셰이더.
/// - `pass`: ShaderPass::FakeShadow 나 HairShadow.
///
/// # 돌려줌
/// (정점, 조각) 글.
//==============================================================================
fn compose_depth_overlay_sources(depth_vertex_shader: &str, depth_fragment_shader: &str, pass: ShaderPass) -> (String, String) {
	let main_index = depth_vertex_shader.rfind("void main() {\n").expect("그림자 깊이 정점 셰이더의 main");
	let (vertex_head, vertex_main) = depth_vertex_shader.split_at(main_index);
	assert!(vertex_main.contains(FAKE_SHADOW_POSITION_ANCHOR) && depth_fragment_shader.contains(FAKE_SHADOW_FRAGMENT_ANCHOR), "그림자 깊이 셰이더에 가짜 그림자의 닻이 없다");
	let fragment_body = depth_fragment_shader.strip_suffix("}\n").expect("그림자 깊이 조각 셰이더의 끝");
	let (shift_uniform, position, fragment_head, fragment_end) = if pass == ShaderPass::HairShadow {
		("", HAIR_SHADOW_POSITION_GLSL, HAIR_SHADOW_FRAGMENT_HEAD_GLSL, HAIR_SHADOW_FRAGMENT_END_GLSL)
	}
	else {
		("uniform vec3 fakeShadowShift;\n", FAKE_SHADOW_POSITION_GLSL, FAKE_SHADOW_FRAGMENT_HEAD_GLSL, FAKE_SHADOW_FRAGMENT_END_GLSL)
	};
	(
		format!("{}{}{}", vertex_head, shift_uniform, vertex_main.replacen(FAKE_SHADOW_POSITION_ANCHOR, position, 1)),
		format!("{}{}", fragment_body.replacen(FAKE_SHADOW_FRAGMENT_ANCHOR, fragment_head, 1), fragment_end),
	)
}

//==============================================================================
/// 메시 꼴 셰이더의 가짜 그림자와 앞머리 그림자 소스 짓기. (원본 readMeshOverlayShader 의 composeSources, 그 셰이더의 그림자 깊이에 넣어 짓는다)
//==============================================================================
fn compose_mesh_overlay_sources(shader: &Shader, request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
	let sources = shader.read_program_sources(&ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), ..*request })?;
	let (vertex_shader, fragment_shader) = compose_depth_overlay_sources(&sources.vertex_shader, &sources.fragment_shader, request.pass?);
	Some(ShaderPassSources { vertex_shader, fragment_shader, attribute_locations: sources.attribute_locations })
}

//==============================================================================
/// LitMaterial 의 가짜 그림자와 앞머리 그림자 소스 짓기. (LIT_OVERLAY_SHADER 의 소스 짓기)
//==============================================================================
fn compose_lit_overlay_sources(request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
	compose_mesh_overlay_sources(&read_lit_mesh_shader(), request)
}

//==============================================================================
/// SkinMaterial 의 가짜 그림자와 앞머리 그림자 소스 짓기. (SKIN_OVERLAY_SHADER 의 소스 짓기)
//==============================================================================
fn compose_skin_overlay_sources(request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
	compose_mesh_overlay_sources(&read_skin_mesh_shader(), request)
}

//==============================================================================
/// UnlitMaterial 의 가짜 그림자와 앞머리 그림자 소스 짓기. (UNLIT_OVERLAY_SHADER 의 소스 짓기)
//==============================================================================
fn compose_unlit_overlay_sources(request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
	compose_mesh_overlay_sources(&read_unlit_shader(), request)
}

//==============================================================================
/// LegacyLitMaterial 의 가짜 그림자와 앞머리 그림자 소스 짓기. (LEGACY_LIT_OVERLAY_SHADER 의 소스 짓기)
//==============================================================================
fn compose_legacy_lit_overlay_sources(request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
	compose_mesh_overlay_sources(&read_legacy_lit_shader(), request)
}

thread_local! {
	/// 메시 꼴 셰이더의 알파 시험 그림자 깊이로 가짜 그림자와 앞머리 그림자를 짓는 셰이더. (원본 meshOverlayShaderTable, ShaderLibrary 에 등록하지 않는다)
	static LIT_OVERLAY_SHADER: Rc<Shader> = Rc::new(Shader::new(ShaderDescription { name: "vanilla/litMesh/shadowOverlay", pass_list: &[ShaderPass::FakeShadow, ShaderPass::HairShadow], compose_sources: Some(compose_lit_overlay_sources), ..ShaderDescription::default() }));
	static SKIN_OVERLAY_SHADER: Rc<Shader> = Rc::new(Shader::new(ShaderDescription { name: "vanilla/skinMesh/shadowOverlay", pass_list: &[ShaderPass::FakeShadow, ShaderPass::HairShadow], compose_sources: Some(compose_skin_overlay_sources), ..ShaderDescription::default() }));
	static LEGACY_LIT_OVERLAY_SHADER: Rc<Shader> = Rc::new(Shader::new(ShaderDescription { name: "vanilla/legacyLit/shadowOverlay", pass_list: &[ShaderPass::FakeShadow, ShaderPass::HairShadow], compose_sources: Some(compose_legacy_lit_overlay_sources), ..ShaderDescription::default() }));
	static UNLIT_OVERLAY_SHADER: Rc<Shader> = Rc::new(Shader::new(ShaderDescription { name: "vanilla/unlit/shadowOverlay", pass_list: &[ShaderPass::FakeShadow, ShaderPass::HairShadow], compose_sources: Some(compose_unlit_overlay_sources), ..ShaderDescription::default() }));
}

//==============================================================================
/// 메시 꼴 셰이더의 가짜 그림자와 앞머리 그림자 셰이더. (원본 readMeshOverlayShader)
/// - 알파 시험은 재질의 바탕색과 오파시티 텍스처를 읽어야 해서 그 셰이더의 그림자 깊이에 넣어 짓는다. (알파 시험이 없으면 툰 셰이더의 것을 같이 쓴다)
///
/// # 돌려줌
/// 두 패스만 내는 셰이더. (엔진의 메시 꼴 셰이더가 아니면 None, 게임이 지은 셰이더의 그림자 깊이 글은 모른다)
//==============================================================================
pub(crate) fn read_mesh_overlay_shader(shader: &Shader) -> Option<Rc<Shader>> {
	if shader.get_id() == read_lit_mesh_shader().get_id() {
		return Some(LIT_OVERLAY_SHADER.with(Rc::clone));
	}
	if shader.get_id() == read_skin_mesh_shader().get_id() {
		return Some(SKIN_OVERLAY_SHADER.with(Rc::clone));
	}
	if shader.get_id() == read_unlit_shader().get_id() {
		return Some(UNLIT_OVERLAY_SHADER.with(Rc::clone));
	}
	if shader.get_id() == read_legacy_lit_shader().get_id() {
		return Some(LEGACY_LIT_OVERLAY_SHADER.with(Rc::clone));
	}
	None
}

//==============================================================================
/// 툰 셰이더의 패스 하나 소스 짓기. (원본 composeToonShaderSources, TOON_SHADER 의 소스 짓기, Shader::read_program_sources 가 푼 요청)
/// - 몸 패스는 두 마스크가 모든 갈래를 켰으면 기본 몸이고, 아니면 꺼진 갈래를 지운 몸이다. 바깥선과 그림자 깊이는 갈래를 지우지 않는다.
/// - 더하는 갈래(shadeGrade, maximumBrightness, vertexShade, sunOverride, rampRowControl, matcapTransform, matcapNormalTexture, hatching, parallax, emissionAnimation, dissolve, characterShadow, shadowExtinction, surfaceCoverage, uvMotion)는 재질 낱말에, 빛 쪽 더하는 갈래(rampRows, specularRamp, rimShade, backlight, environmentDiffuse, lightProbeDiffuse, lightmapDiffuse, lightmapDirection, ambientOcclusionColor, rimLift)는 장면 낱말에 그 비트가 있을 때만 몸에 넣는다.
/// - 바깥선 패스는 재질 낱말 자리를 바깥선 낱말(TOON_OUTLINE_FEATURE_BIT_LIST)로 읽는다. 그 비트의 바깥선 갈래만 넣고, 없으면(None) 기본 바깥선이다.
///   재질 낱말이 없으면(모든 키워드) 기본 몸이라 넣지 않는다. 장면 낱말이 없으면 빛 쪽 갈래를 넣지 않는다.
/// - 그림자 깊이와 깊이와 노멀 판과 가짜 그림자와 앞머리 그림자 패스는 재질 낱말의 디졸브 비트와, 알파 시험이면 텍스처 좌표 움직임 비트만 본다. (없으면 기본 깊이)
//==============================================================================
fn compose_toon_shader_sources(request: &ShaderProgramRequest) -> Option<ShaderPassSources> {
	let is_dissolved = request.material_keyword_mask.is_some_and(|material_keyword_mask| material_keyword_mask & TOON_DRAW_FEATURE_DISSOLVE != 0);
	let is_alpha_test_uv_moved = request.is_alpha_tested && request.material_keyword_mask.is_some_and(|material_keyword_mask| material_keyword_mask & TOON_DRAW_FEATURE_UV_MOTION != 0);
	// 깊이와 노멀 판은 재질과 다른 키워드에 상관없는 선의 판 프로그램이다. (ScreenOutline 이 짓는 것, 모프면 모프 선의 판, 디졸브면 디졸브 선의 판)
	if request.pass == Some(ShaderPass::DepthNormals) {
		return Some(crate::graphics3d::screenoutline::read_depth_normals_program_sources(request.is_morphed, is_dissolved, request.is_alpha_tested, is_alpha_test_uv_moved));
	}
	let disabled_features: Vec<&str> = match (request.pass, request.material_keyword_mask) {
		(Some(ShaderPass::Forward), Some(material_keyword_mask)) => {
			let scene_keyword_mask = request.scene_keyword_mask.unwrap_or(TOON_LIGHT_FEATURE_ALL);
			if is_full_feature_mask(material_keyword_mask, scene_keyword_mask) { Vec::new() } else { ToonRenderer::read_disabled_features(material_keyword_mask, scene_keyword_mask) }
		}
		_ => {
			Vec::new()
		}
	};
	let color_space = request.color_space.unwrap_or_else(read_engine_color_space);
	let enabled_features: Vec<&str> = match (request.pass, request.material_keyword_mask) {
		(Some(ShaderPass::Forward), Some(material_keyword_mask)) => {
			TOON_ADDED_FEATURE_LIST.iter().copied().filter(|feature| {
				match TOON_DRAW_FEATURE_LIST.iter().position(|name| name == feature) {
					Some(index) => {
						material_keyword_mask & TOON_DRAW_FEATURE_BIT_LIST[index] != 0
					}
					None => {
						let index = TOON_LIGHT_FEATURE_LIST.iter().position(|name| name == feature).expect("더하는 갈래 이름");
						request.scene_keyword_mask.is_some_and(|scene_keyword_mask| scene_keyword_mask & (1 << index) != 0)
					}
				}
			}).collect()
		}
		_ => {
			Vec::new()
		}
	};
	// 바깥선 패스는 재질 낱말 자리에 바깥선 낱말을 받는다. (0 보다 크면 그 갈래를 넣고, 없으면 기본 바깥선)
	let outline_features: Vec<&str> = match (request.pass, request.material_keyword_mask) {
		(Some(ShaderPass::Outline), Some(outline_feature_mask)) => {
			TOON_OUTLINE_FEATURE_LIST.iter().zip(TOON_OUTLINE_FEATURE_BIT_LIST.iter()).filter(|(_, bit)| outline_feature_mask & **bit != 0).map(|(feature, _)| *feature).collect()
		}
		_ => {
			Vec::new()
		}
	};
	let is_depth_pass = matches!(request.pass, Some(ShaderPass::ShadowCaster | ShaderPass::FakeShadow | ShaderPass::HairShadow));
	let depth_features: Vec<&str> = TOON_DEPTH_FEATURE_LIST.into_iter().filter(|feature| is_depth_pass && if *feature == "uvMotion" { is_alpha_test_uv_moved } else { is_dissolved }).collect();
	let sources = compose_toon_base_program_sources(request.material, request.instance_layout, request.is_ambient_occlusion, color_space, &disabled_features, request.is_morphed, request.is_lod_faded, &enabled_features, &outline_features, &depth_features);
	let (vertex_shader, fragment_shader) = match request.pass? {
		ShaderPass::Forward => {
			(sources.solid_vertex_shader, sources.solid_fragment_shader)
		}
		ShaderPass::Outline => {
			(sources.outline_vertex_shader, sources.outline_fragment_shader)
		}
		ShaderPass::ShadowCaster if request.is_alpha_tested => {
			(sources.depth_alpha_test_vertex_shader, sources.depth_alpha_test_fragment_shader)
		}
		ShaderPass::ShadowCaster => {
			(sources.depth_vertex_shader, sources.depth_fragment_shader)
		}
		pass @ (ShaderPass::FakeShadow | ShaderPass::HairShadow) => {
			if request.is_alpha_tested {
				compose_depth_overlay_sources(&sources.depth_alpha_test_vertex_shader, &sources.depth_alpha_test_fragment_shader, pass)
			}
			else {
				compose_depth_overlay_sources(&sources.depth_vertex_shader, &sources.depth_fragment_shader, pass)
			}
		}
		_ => {
			return None;
		}
	};
	Some(ShaderPassSources { vertex_shader, fragment_shader, attribute_locations: sources.attribute_locations })
}

//==============================================================================
/// 구가 절두체 안에 드는지. (extract_frustum_planes 의 면 여섯, 원본 isSphereInFrustum)
///
/// # 인자
/// - `frustum_planes`: extract_frustum_planes 의 결과.
/// - `sphere`: [x, y, z, 반지름].
///
/// # 돌려줌
/// 절두체 안에 들거나 걸치면 true.
//==============================================================================
pub fn is_sphere_in_frustum(frustum_planes: &[[f64; 4]; 6], sphere: &[f64; 4]) -> bool {
	frustum_planes.iter().all(|plane| plane[0] * sphere[0] + plane[1] * sphere[1] + plane[2] * sphere[2] + plane[3] >= -sphere[3])
}

//==============================================================================
/// 그리기 전에 부르는 콜백. (프로그램, GL, 프로그램 종류, 머티리얼의 유니폼을 쓸 때)
//==============================================================================
pub type ToonBeforeDrawCallback<'a> = &'a dyn Fn(&ShaderProgram, &GlContext, ToonProgramKind);

//==============================================================================
/// 모형 하나를 그릴 때의 꼴.
///
/// # 예제
/// 틴트, 바깥선 색과 굵기, 반투명을 그리기마다 바꾸기
/// ```rust
/// use vanilla::{ToonBlendMode, ToonDrawOptions};
///
/// let options = ToonDrawOptions {
/// 	tint_color: [1.0, 0.6, 0.6, 1.0],
/// 	alpha: 0.5,
/// 	outline_color: Some([0.1, 0.06, 0.08, 1.0]),
/// 	outline_width_scale: 1.5,
/// 	..ToonDrawOptions::default()
/// };
/// assert!(options.has_outline && options.is_culled);
/// assert_eq!(options.blend_mode, ToonBlendMode::Alpha);
/// ```
//==============================================================================
#[derive(Clone, Copy)]
pub struct ToonDrawOptions<'a> {
	/// 틴트 색. ([r, g, b, a] sRGB, 기본 흰색, tint_amount 가 없으면 바탕색에 곱한다, 알파는 불투명도에 곱한다)
	pub tint_color: [f64; 4],
	/// 불투명도. (기본 1, 1 보다 작으면 비치는 것으로 그린다)
	pub alpha: f64,
	/// 셰이더를 든 재질. (LitMaterial, SkinMaterial, UnlitMaterial 이나 MeshMaterial 을 지은 게임 재질, None 이면 툰, 원본은 material 칸에 같이 준다)
	/// - 툰 재질 칸(material)과 툰 텍스처, 그늘, 바깥선 칸은 읽지 않는다. 틴트, 알파, 빛남, UV 옮김, 색 배, 소프트 엣지, 빛 묶음, 그림자, 뼈대, 모프, LOD 페이드는 그대로 걸린다.
	/// - blend_mode 가 Alpha 면 재질의 섞는 방식을, alpha_cutoff 가 0 이면 재질의 알파 시험 문턱을 쓴다.
	pub mesh_material: Option<&'a dyn MeshMaterial>,
	/// 본 행렬의 수. (write_skin_pose 가 셈한 것, 본마다 16, None 이면 뼈대로 움직이지 않는다)
	pub joint_matrices: Option<&'a [f32]>,
	/// 바깥선 껍데기를 그릴지. (기본 true)
	pub has_outline: bool,
	/// 화면 밖이면 거를지. (기본 true)
	pub is_culled: bool,
	/// 그림자를 드리울지. (기본 true, ToonDrawQueue::draw_shadows 만 읽는다)
	pub casts_shadow: bool,
	/// 그림자만 드리울지. (기본 false, 몸, 바깥선, 선의 판에는 그리지 않는다, 그림자용으로 가벼운 메시를 따로 줄 때, 유니티 ShadowCastingMode.ShadowsOnly 와 같다, 원본 isShadowOnly)
	pub is_shadow_only: bool,
	/// 몸을 그릴지. (기본 true, false 면 바깥선만 그린다)
	pub is_body_drawn: bool,
	/// 틴트를 섞는 몫. (0 ~ 1, 주면 틴트를 곱하지 않고 sRGB 로 섞는다, 맞은 번쩍임, 고장 빨강)
	pub tint_amount: Option<f64>,
	/// 꼭짓점 빛남의 배. (기본 1)
	pub glow_scale: f64,
	/// 마지막 선형 색의 배. (기본 1, 거울에 비친 모습을 어둡게)
	pub color_scale: f64,
	/// 빛남 색. ([r, g, b] sRGB, 기본 검정)
	pub emissive_color: [f64; 3],
	/// 빛남 색의 세기. (선형 배, 기본 1)
	pub emissive_intensity: f64,
	/// 바탕색 텍스처. (바탕색에 곱함, 알파는 불투명도에, None 이면 없음)
	pub base_color_texture: Option<GlTexture>,
	/// 빛남 텍스처. (빛남 색에 곱함, None 이면 없음)
	pub emissive_texture: Option<GlTexture>,
	/// UV 옮김과 배. ([u 옮김, v 옮김, u 배, v 배], KHR_texture_transform 의 offset, scale)
	pub uv_transform: [f64; 4],
	/// 데칼 텍스처. (바탕색 위에 알파로 덮는다, 색 = 텍스처 x decal_color, None 이면 없음)
	pub decal_texture: Option<GlTexture>,
	/// 데칼 색. (텍스처에 곱한다, 기본 흰색)
	pub decal_color: [f64; 3],
	/// 데칼이 그 색으로 빛나는 몫. (기본 0)
	pub decal_emission: f64,
	/// 데칼 UV 옮김과 배. ([u 옮김, v 옮김, u 배, v 배], 묶음 그림의 한 칸을 고를 때)
	pub decal_uv_transform: [f64; 4],
	/// 불투명도가 그보다 작은 화소를 버린다. (0 이면 끔, glTF MASK)
	pub alpha_cutoff: f64,
	/// LOD 교차 페이드 값. (-1 ~ 1, 기본 1, LodGroup::get_level_fade 의 값을 그대로 준다, 1 보다 작으면 몸, 바깥선 껍데기, 그림자 깊이를 4x4 순서 디더로 지운다, 원본 lodFade)
	/// - 0 이상이면 디더 문턱이 lod_fade 보다 작은 화소를, 음수면 문턱이 -lod_fade 이상인 화소를 남긴다. 같은 크기의 x 와 -x 는 서로 엇갈린 화소를 남겨 두 단계가 겹치거나 비지 않는다.
	/// - 인스턴스마다가 아니라 그리기마다의 값이다. (인스턴스 꼴은 그대로, 값이 다른 그리기는 자동 인스턴싱으로 묶지 않는다, 화면 공간 바깥선의 선의 판은 디더 없이 그린다)
	pub lod_fade: f64,
	/// 섞는 방식. (기본 ToonBlendMode::Alpha, Alpha 가 아니면 비치는 것으로 그린다)
	pub blend_mode: ToonBlendMode,
	/// 몸과 바깥선 껍데기에 같이 거는 스텐실. (None 이면 재질의 것, 재질도 없으면 스텐실을 쓰지 않는다, 원본 stencilState)
	/// - 재질의 것을 이 그리기만 끄려면 Some(StencilState::default()) 를 준다. (늘 통과하고 아무것도 바꾸지 않는다)
	/// - 그림자 깊이 판과 선의 판에는 걸지 않는다. 프로브를 찍는 판에는 스텐실이 없어 걸지 않는다. 값이 다른 그리기는 자동 인스턴싱으로 묶지 않는다. 셰이더는 바뀌지 않는다. (유니티 툰 셰이더의 Stencil, lilToon 의 Stencil 자리)
	/// - 깊이 먼저(is_depth_prepassed)와 같이 주면 깊이만 먼저 그릴 때는 스텐실을 견주기만 하고 색을 칠할 때 한 번 바꾼다. 깊이 비교가 LessEqual 이 아닌 그리기는 깊이를 먼저 그리지 않는다.
	pub stencil_state: Option<StencilState>,
	/// 깊이 비교. (None 이면 재질의 것, 재질도 없으면 LessEqual, Greater 면 다른 것에 가려진 자리만 그린다, 그림자 깊이 판과 선의 판에는 걸지 않는다, 원본 depthCompare)
	pub depth_compare: Option<CompareFunction>,
	/// 깊이를 쓸지. (None 이면 불투명하면 쓰고 비치면 쓰지 않는다, 비치는 것에 Some(true) 를 주면 그 그리기는 깊이를 쓴다, 원본 depthWrite)
	pub depth_write: Option<bool>,
	/// 그리기 줄이 그리는 차례 값. (0 ~ 5000, 기본 -1 이면 재질의 것, 재질도 정하지 않았으면 불투명 2000, 알파 시험 2450, 비침 3000, 원본 renderQueue)
	/// - 작은 것부터 그린다. 렌더러를 바로 부르면 부른 차례대로라 보지 않는다. 불투명한 것과 비치는 것은 이 값과 상관없이 따로 모아 그린다.
	/// - 바깥선 껍데기는 불투명한 몸을 다 그린 뒤 같은 차례로 그린다. 스텐실에 기대는 차례(눈썹 다음 머리카락 같은 것)는 이 값으로 정한다.
	pub render_queue: i32,
	/// 몸과 바깥선 대신 가짜 그림자를 그릴지. (기본 false, draw_mesh_fake_shadow 와 같다, 그리기 줄과 인스턴스 그리기에 넘길 때, 원본 isFakeShadow)
	/// - 머리카락이 얼굴에 드리우는 또렷한 그림자를 그림자 맵 없이 그리는 데 쓴다.
	///   모형을 normalize(해가 나아가는 쪽 + fake_shadow_direction) x fake_shadow_offset 만큼 밀어, 바탕색에 fake_shadow_color 를 곱한다.
	/// - 해는 그리기의 빛 묶음(light_set)의 것이고, sun_direction_override 를 주면 몸처럼 그것으로 바꾼다. 색은 선형 색을 담는 판이면 선형으로 바꿔 곱한다. 빛, 텍스처 색, 틴트는 읽지 않는다.
	/// - 그릴 자리는 꼴의 stencil_state 로 고른다. (재질의 것은 보지 않는다) 얼굴이 51 을 남기고 머리카락이 0 을 남긴 뒤, 가짜 그림자를 reference 51, compare Equal 로 그리면 얼굴에만 나온다.
	///   compare 가 Equal 이고 pass_operation 이 Keep 이면 엔진이 IncrementWrap 으로 바꿔 걸어, 머리카락이 여러 겹이거나 여러 모형의 그림자가 겹쳐도 한 번만 어두워진다. (그린 자리의 스텐실이 1 커진다, Keep 밖의 연산을 주면 그대로 쓴다)
	/// - depth_compare 의 기본은 Always 다. (민 머리카락이 얼굴 속에 묻혀도 나오게, 앞에 다른 것이 있으면 그것이 스텐실을 바꾸게 한다) depth_write 의 기본은 쓰지 않음이다.
	/// - 그리기 줄은 비치는 것으로 다뤄 불투명한 것과 바깥선 뒤에 그리고, render_queue 의 기본은 2500 이라 비치는 것 가운데 먼저다. 그림자를 드리우지 않고 선의 판과 프로브에 들지 않는다.
	/// - 모프, 뼈대, 머티리얼 정점 조각, 디졸브, alpha_cutoff (바탕 텍스처 알파), lod_fade 는 몸과 같이 걸린다. mesh_material 을 주면 정점 조각과 알파 시험은 재질의 것이다. (cull_mode 는 몸과 같다)
	pub is_fake_shadow: bool,
	/// 가짜 그림자가 바탕색에 곱하는 색. ([r, g, b] sRGB, 기본 [0.8, 0.7, 0.75], 원본 fakeShadowColor)
	pub fake_shadow_color: [f64; 3],
	/// 가짜 그림자를 미는 거리. (월드, 기본 0.02, 원본 fakeShadowOffset)
	pub fake_shadow_offset: f64,
	/// 가짜 그림자를 밀 때 해가 나아가는 쪽(길이 1)에 더할 방향. (월드 [x, y, z], 기본 [0, 0, 0], 원본 fakeShadowDirection)
	pub fake_shadow_direction: [f64; 3],
	/// 앞머리 그림자를 드리우는 것인지. (기본 false, 머리카락에 준다, 그리기 줄이 읽어 품질 단계에 맞는 길로 그린다, DrawQueue3D::set_hair_shadow, 렌더러를 바로 부르면 보지 않는다, 원본 isHairShadowCaster)
	pub is_hair_shadow_caster: bool,
	/// 앞머리 그림자를 받는 것인지. (기본 false, 얼굴에 준다, is_hair_shadow_caster 와 같이 그리기 줄이 읽는다, 원본 receivesHairShadow)
	pub receives_hair_shadow: bool,
	/// 가장자리를 엷게 하는 지수. (pow(|dot(N, V)|, soft_edge) 를 불투명도에 곱한다, 0 이면 끔, 프레넬 꼴)
	pub soft_edge: f64,
	/// 감기를 뒤집어 그릴지. (None 이면 모형 행렬의 행렬식이 음수일 때 스스로 뒤집는다, 보기 행렬이 거울에 비쳤으면 그것도 더해 뒤집는다)
	pub is_mirrored: Option<bool>,
	/// 몸의 꼭짓점 번호 가운데 그릴 첫 자리. (GLB 재질 범위, 숨긴 부분)
	pub index_start: usize,
	/// 몸의 꼭짓점 번호 가운데 그릴 수. (0 이면 끝까지)
	pub index_count: usize,
	/// 바깥선 껍데기의 꼭짓점 번호 가운데 그릴 첫 자리.
	pub outline_index_start: usize,
	/// 바깥선 껍데기의 꼭짓점 번호 가운데 그릴 수. (0 이면 끝까지)
	pub outline_index_count: usize,
	/// 셰이더 조각을 끼울 머티리얼. (None 이면 기본 프로그램, toonmaterial.rs 머리말)
	pub material: Option<&'a ToonMaterial>,
	/// 머티리얼 텍스처. ([(유니폼 이름, 텍스처)], 유닛 8 부터 TOON_MAXIMUM_MATERIAL_TEXTURES 개까지)
	pub textures: &'a [(&'a str, GlTexture)],
	/// 그리기 전에 부르는 콜백. (프로그램, GL, 프로그램 종류, 머티리얼의 유니폼을 쓸 때)
	pub on_before_draw: Option<ToonBeforeDrawCallback<'a>>,
	/// 그 그리기의 빛 묶음. (None 이면 렌더러의 기본 묶음)
	pub light_set: Option<&'a ToonLightSet>,
	/// 비치는 것의 묶음 번호. (같은 번호는 한 덩어리로 정렬한다, ToonDrawQueue 만 읽는다)
	pub group: Option<u32>,
	/// 묶음의 깊이만 먼저 그릴지. (ToonDrawQueue 만 읽는다)
	pub is_depth_prepassed: bool,
	/// 후처리 뒤 그리기 자리로 보낼지. (기본 false, ToonDrawQueue 만 읽는다, 참이면 장면에서 빠지고 맡긴 ToonPostProcess 의 톤매핑, 블룸, 색 보정 뒤 FXAA 앞에 화면 색으로 그린다, 원본 isDrawnAfterPostProcess)
	pub is_drawn_after_post_process: bool,
	/// 그림자를 받을지. (false 면 해의 그림자를 보지 않는다)
	pub receives_shadow: bool,
	/// 빛을 받는 몫 x 에 더할 값. (그늘 경계를 옮긴다, 길티기어 Xrd 의 꼭짓점 색 문턱, 유니티 툰 셰이더의 Shading Grade Map 꼴, 표면 조각이 surface.shadeOffset 으로 더 고칠 수 있다)
	pub shade_offset: f64,
	/// 하이라이트 배. (0 이면 이 그리기는 하이라이트가 없다, 재질마다의 세기)
	pub specular_scale: f64,
	/// 림 빛 배. (0 이면 이 그리기는 림 빛이 없다)
	pub rim_scale: f64,
	/// 접선 공간 노멀 맵. (RGB = 노멀 x 0.5 + 0.5, 접선 틀은 화면 미분으로 셈하니 모형에 접선 어트리뷰트가 없어도 된다, 색 자료가 아니니 ToonTextureOptions 의 is_color_data 를 false 로 짓는다, None 이면 없음)
	pub normal_texture: Option<GlTexture>,
	/// 맵 노멀의 xy 배. (기본 1, 0 이면 모형 노멀 그대로, glTF normalTexture.scale 과 같은 셈)
	pub normal_scale: f64,
	/// 상자 투영 배. (기본 0 이면 끔, 주면 바탕색과 노멀 맵을 모형 좌표의 상자 투영(면 노멀이 가장 큰 축의 나머지 두 좌표 x 값)으로 읽는다, UV 없는 모형용, 유니티 Triplanar, 언리얼 WorldAlignedTexture)
	pub box_projection_scale: f64,
	/// 밝기 바닥. (기본 0, 빛을 받는 몸 색의 확산 몫을 바탕색 x 이 값 아래로 내리지 않아 그늘이 새까맣게 가라앉지 않는다, 하이라이트, 림, 빛남은 그 위에 그대로 더한다, lilToon 의 明るさの下限, 유니티 툰 셰이더의 최소 밝기)
	pub minimum_brightness: f64,
	/// 밝기 천장. (기본 0 이면 끔, 확산 몫을 바탕색 x 이 값 위로 올리지 않아 센 빛에 하얗게 날지 않는다, 채널마다, 확산 = 바탕색 x clamp(빛, minimum_brightness, maximum_brightness), 하이라이트, 림, 빛남은 그 위에 그대로 더한다, lilToon 의 明るさの上限)
	/// - 0 보다 큰 값을 준 그리기만 기능 비트 maximumBrightness 로 그 셈을 넣은 몸 변형으로 그린다. (0 이면 셈이 없다)
	pub maximum_brightness: f64,
	/// 마스크 텍스처. (텍셀마다 R 을 하이라이트, G 를 림, B 를 매트캡 세기에 곱하고, A 는 shade_grade_strength 로 그늘 경계를 옮긴다, UV 는 노멀 맵과 같다, 색 자료가 아니니 ToonTextureOptions 의 is_color_data 를 false 로 짓는다, None 이면 없음, 유니티 툰 셰이더의 High Color Mask, Rim Light Mask, MatCap Mask)
	pub mask_texture: Option<GlTexture>,
	/// 그늘 경계 옮김 세기. (기본 0 이면 끔, mask_texture 의 A 를 (A x 2 - 1) x 이 값으로 shade_offset 처럼 빛을 받는 몫에 더한다, 0.5 는 그대로, 밝을수록 빛 쪽, 해, 채움 빛, 점광 모두)
	/// - 유니티 툰 셰이더의 Shading Grade Map, lilToon 의 AO マップ, 언리얼 툰 프로필의 diffuse_ramp_offset_texture 와 같은 셈이다.
	/// - mask_texture 와 0 보다 큰 값을 함께 준 그리기만 기능 비트 shadeGrade 로 그 셈을 넣은 몸 변형으로 그린다.
	pub shade_grade_strength: f64,
	/// 그늘 색 텍스처. (sRGB 색 자료, UV 는 노멀 맵과 같다, shade_color_blend 로 그늘 쪽 바탕색을 정하고 해를 받는 몫으로 바탕색과 섞는다, 해를 다 받는 밝은 면은 그대로, None 이면 없음, 유니티 툰 셰이더의 1st Shade Map, 길티기어 Xrd 의 틴트 텍스처, lilToon 의 그늘 색 텍스처)
	pub shade_color_texture: Option<GlTexture>,
	/// 그늘 색 텍스처를 쓰는 방식. (기본 ToonShadeColorBlend::Multiply 면 그늘 쪽 바탕색 x 텍셀, Replace 면 텍셀)
	pub shade_color_blend: ToonShadeColorBlend,
	/// 얼굴 그림자 맵. (R 이 문턱, 빛이 face_right 쪽에서 올 때를 그린 것, 색 자료가 아니니 ToonTextureOptions 의 is_color_data 를 false 로 짓는다, 해의 램프 자리와 받는 몫만 바꾼다, None 이면 없음, 하이파이 러시, 명조의 얼굴 그림자, 언리얼 툰의 거리장 램프 오프셋)
	pub face_shadow_texture: Option<GlTexture>,
	/// 얼굴 그림자 맵의 머리 앞. ([x, y, z] 월드, 기본 [0, 0, 1], 길이는 1 로 맞추고 0 이면 기본, 뼈대 캐릭터는 머리 뼈의 앞을 그리기마다 준다)
	pub face_forward: [f64; 3],
	/// 얼굴 그림자 맵의 머리 오른쪽. ([x, y, z] 월드, 기본 [1, 0, 0], 얼굴 UV 의 u 가 커지는 쪽, 길이는 1 로 맞추고 0 이면 기본)
	pub face_right: [f64; 3],
	/// 얼굴 그림자 맵 문턱 경계의 부드러움. (기본 0.02)
	pub face_shadow_softness: f64,
	/// 머리카락 하이라이트 첫째 겹 색. ([r, g, b] sRGB, 기본 흰색)
	pub hair_highlight_color: [f64; 3],
	/// 머리카락 하이라이트 첫째 겹 세기. (기본 0 이면 끔, 둘째 겹과 함께 0 이면 기능 비트로 셈이 빠진다)
	pub hair_highlight_strength: f64,
	/// 머리카락 하이라이트 첫째 겹 지수. (기본 80, 클수록 띠가 가늘다)
	pub hair_highlight_exponent: f64,
	/// 머리카락 하이라이트 첫째 겹 이동. (기본 0.1, 접선을 노멀 쪽으로 옮겨 띠를 결을 따라 옮긴다)
	pub hair_highlight_shift: f64,
	/// 머리카락 하이라이트 둘째 겹 색. ([r, g, b] sRGB, 기본 [1, 0.9, 0.8])
	pub hair_highlight_secondary_color: [f64; 3],
	/// 머리카락 하이라이트 둘째 겹 세기. (기본 0 이면 끔)
	pub hair_highlight_secondary_strength: f64,
	/// 머리카락 하이라이트 둘째 겹 지수. (기본 20)
	pub hair_highlight_secondary_exponent: f64,
	/// 머리카락 하이라이트 둘째 겹 이동. (기본 -0.1)
	pub hair_highlight_secondary_shift: f64,
	/// 머리카락 하이라이트 띠 경계의 부드러움. (기본 0.1)
	pub hair_highlight_feather: f64,
	/// 머리카락 결 접선의 UV 쪽. (기본 ToonHairTangentAxis::V, 원본 hairTangentAxis "v" 와 "u")
	pub hair_tangent_axis: ToonHairTangentAxis,
	/// 머리카락 이동 텍스처. (R 을 텍셀마다 두 겹의 이동에 더하는 잡음, 0 ~ 1 을 -0.5 ~ 0.5 로, 색 자료가 아니니 is_color_data 를 false 로, 하이라이트를 켠 그리기만 읽는다, None 이면 없음)
	pub hair_shift_texture: Option<GlTexture>,
	/// 컨트롤 텍스처. (원본 controlTexture, 채널마다 다른 값을 묶은 한 장, R 은 머리카락 하이라이트 이동 잡음, G 는 램프 줄 고르기(ramp_row_from_control), B 는 시차 높이(is_parallax_height_from_control), A 는 다음 기능의 자리, 색 자료가 아니니 is_color_data 를 false 로, UV 는 노멀 맵과 같다, 주면 hair_shift_texture 는 쓰지 않는다, None 이면 없음)
	pub control_texture: Option<GlTexture>,
	/// 컨트롤 텍스처 R 잡음의 머리카락 하이라이트 이동 배. (원본 hairShiftScale, 기본 0 이면 끔, (R - 0.5) x 배, 1 이면 hair_shift_texture 와 같은 화소, control_texture 를 줄 때만 본다)
	pub hair_shift_scale: f64,
	/// 꼭짓점 그늘 문턱 채널. (원본 vertexShadeOffsetChannel, 기본 None 이면 끔, 꼭짓점 무늬 칸(vertexDetail)의 그 채널 c 로 (c x 2 - 1) x vertex_shade_offset_scale 을 shade_offset 처럼 빛을 받는 몫에 더한다)
	/// - 0.5 는 그대로, 해, 채움 빛, 점광 모두다. (길티기어 Xrd 의 꼭짓점 색 문턱) 무늬 칸은 ToonPartOptions::detail, MeshBuilder::write_vertex_details, read_glb_arrays_with_options 의 ToonVertexColorUsage::Detail(COLOR_0 의 RGBA) 로 담는다.
	/// - 무늬 칸을 쓰는 셰이더 조각(머티리얼)의 모형에는 이 채널을 고르지 않는다. 채널을 고른 그리기만 기능 비트 vertexShade 로 그 셈을 넣은 몸 변형으로 그린다. (문턱 배 0 은 끈 것)
	pub vertex_shade_offset_channel: Option<ToonVertexDetailChannel>,
	/// 꼭짓점 그늘 문턱 배. (원본 vertexShadeOffsetScale, 기본 1, 유한한 수가 아니면 1, 0 이면 끔)
	pub vertex_shade_offset_scale: f64,
	/// 꼭짓점 확산 세기 채널. (원본 vertexDiffuseChannel, 기본 None 이면 끔, k = mix(1, 그 채널, vertex_diffuse_strength) 로 해를 받는 몫(그림자를 곱하기 전) c 를 mix(1, c, k) 로 바꾼다)
	/// - k 가 0 이면 늘 밝다. (붕괴3rd 의 꼭짓점 색 마스크로 얼굴 확산 줄이기, 얼굴 그림자 맵을 준 그리기는 얼굴 문턱으로 정한 몫에 건다) 채움 빛과 점광은 그대로다.
	pub vertex_diffuse_channel: Option<ToonVertexDetailChannel>,
	/// 꼭짓점 확산 세기. (원본 vertexDiffuseStrength, 0 ~ 1 로 자른다, 기본 1, 유한한 수가 아니면 1, 0 이면 끔)
	pub vertex_diffuse_strength: f64,
	/// 해 방향 덮기. (원본 sunDirectionOverride, [x, y, z] 빛이 나아가는 쪽, 기본 None 이면 끔, 길이가 0 이거나 유한한 수가 아니면 끔)
	/// - 해의 확산, 하이라이트, 머리카락 하이라이트, 림, 림 그늘, 얼굴 그림자 맵이 덮은 방향을 쓰고 해 그림자 맵은 진짜 해 그대로다.
	/// - 길티기어 Xrd 의 캐릭터마다 빛 방향, 유니티 툰 셰이더의 내장 빛 방향, lilToon 의 ライト方向のオーバーライド, 명조의 캐릭터 빛 파이프라인과 같은 뜻이다.
	/// - 렌더러가 그리기마다 월드 방향으로 셈해 올리고, 준 그리기만 기능 비트 sunOverride 로 그린다. Object 공간의 그리기는 자동 인스턴싱으로 묶지 않는다.
	///   draw_mesh_instanced 는 첫 인스턴스의 행렬, draw_mesh_instance_buffer 는 단위 행렬로 셈한다. (인스턴스마다 돌리지 않는다)
	pub sun_direction_override: Option<[f64; 3]>,
	/// 해 방향 덮기의 공간. (원본 sunDirectionSpace, 기본 ToonSunDirectionSpace::Object 면 모형 행렬의 3x3 을 곱함, View 면 카메라 공간, World 면 월드)
	pub sun_direction_space: ToonSunDirectionSpace,
	/// 해 방향 덮기의 합치기. (원본 sunDirectionBlend, 기본 ToonSunDirectionBlend::Replace 면 덮은 방향, Add 면 장면 해 방향(길이 1)에 덮은 방향(준 길이가 무게)을 더해 정규화)
	pub sun_direction_blend: ToonSunDirectionBlend,
	/// 여러 줄 램프 텍스처에서 읽을 확산 줄. (원본 rampRow, 기본 0, 확산 줄 수 - 1 로 막는다, 반사 줄이 있으면 반사도 같은 줄)
	/// - 빛 묶음의 램프 텍스처가 확산 줄 둘 이상이거나 반사 줄을 가질 때만 화면에 닿는다. (ToonLightSet::set_ramp_texture_with_options, 빛 기능 비트 rampRows)
	/// - 붕괴3rd 의 Multi-Channel 2D Ramp 처럼 재질마다 다른 램프를 한 텍스처의 줄로 고른다.
	pub ramp_row: u32,
	/// 컨트롤 텍스처 G 로 램프 줄 고르기. (원본 rampRowFromControl, 기본 false, true 고 control_texture 를 주면 텍셀마다 G x (확산 줄 수 - 1) 을 반올림한 줄, ramp_row 는 보지 않는다)
	/// - 여러 줄 램프 텍스처를 쓰는 빛 묶음에서만 기능 비트 rampRowControl 로 그 셈을 넣은 몸 변형으로 그린다. (피부, 옷, 머리카락을 한 재질에서 다른 램프로)
	pub ramp_row_from_control: bool,
	/// 반사 램프 좌표 옮김 세기. (원본 specularRampOffsetStrength, 기본 0 이면 끔, 음수도 받는다, 유한한 수가 아니면 0)
	/// - 반사 램프(ToonLightSet::set_specular_ramp 나 램프 텍스처의 반사 줄)를 쓰는 빛 묶음에서 mask_texture 의 A 를 (A x 2 - 1) x 세기로 블린 퐁 값에 더해 램프를 읽는다.
	/// - 언리얼 툰 프로필의 specular_ramp_offset_texture 와 같은 뜻이다. A 는 shade_grade_strength 와 같은 채널이다.
	pub specular_ramp_offset_strength: f64,
	/// 매트캡 텍스처. (보기 공간 노멀로 읽는 공 그림, None 이면 없음)
	pub matcap_texture: Option<GlTexture>,
	/// 매트캡 세기.
	pub matcap_strength: f64,
	/// 매트캡 섞기. (곱하기나 더하기)
	pub matcap_blend: ToonMatcapBlend,
	/// 매트캡 흐림. (원본 matcapBlur, 기본 0, 매트캡을 읽는 밉 단계, 밉을 지은 텍스처만 흐려진다, 유한하지 않거나 0 이하면 0)
	/// - 매트캡 텍스처와 함께 기본값이 아닌 매트캡 꼴(흐림, UV 배, 돌림, 기울임 고정, 마스크 반전)을 준 그리기만 기능 비트 matcapTransform 으로 그 셈을 넣은 몸 변형으로 그린다. (유니티 툰 셰이더 MatCap 의 Blur Level)
	pub matcap_blur: f64,
	/// 매트캡 UV 배. (원본 matcapUvScale, 기본 1, 가운데 둘레로, 1 보다 크면 텍스처의 가운데 쪽만 읽어 크게 보인다, 유한하지 않거나 0 이하면 1, 유니티 툰 셰이더 MatCap 의 Scale)
	pub matcap_uv_scale: f64,
	/// 매트캡 UV 돌림. (원본 matcapUvRotation, 라디안, 기본 0, 가운데 둘레로 u 쪽에서 v 쪽으로, 유한하지 않으면 0, 유니티 툰 셰이더 MatCap 의 Rotate)
	pub matcap_uv_rotation: f64,
	/// 매트캡 기울임 고정. (원본 isMatcapRollStabilized, 기본 false, true 면 천사 고리처럼 카메라 기울임만큼 되돌려 돌려 카메라를 기울여도 매트캡이 따라 돌지 않는다, 유니티 툰 셰이더의 Camera Rolling Stabilizer)
	pub is_matcap_roll_stabilized: bool,
	/// 매트캡 마스크 반전. (원본 isMatcapMaskInverted, 기본 false, true 면 매트캡 마스크(mask_texture 의 B)를 1 - B 로 쓴다, 마스크가 없으면 매트캡이 없다, 유니티 툰 셰이더의 Inverse MatCap Mask)
	pub is_matcap_mask_inverted: bool,
	/// 매트캡 전용 노멀 맵. (원본 matcapNormalTexture, 접선 공간, 색 자료가 아니니 is_color_data 를 false 로, 모형 노멀에 얹어 매트캡만 그 노멀로 읽는다, 표면 노멀 맵과 따로, None 이면 없음)
	/// - 매트캡 텍스처와 같이 준 그리기만 기능 비트 matcapNormalTexture 로 그 셈을 넣은 몸 변형으로 그린다. (유니티 툰 셰이더 MatCap 의 전용 노멀 맵)
	pub matcap_normal_texture: Option<GlTexture>,
	/// 매트캡 전용 노멀 맵의 xy 배. (원본 matcapNormalScale, 기본 1, 유한하지 않으면 1)
	pub matcap_normal_scale: f64,
	/// 매트캡 전용 노멀 맵의 UV 옮김. (원본 matcapNormalUvTransform, [u 옮김, v 옮김, u 배, v 배], 기본 [0, 0, 1, 1])
	pub matcap_normal_uv_transform: [f64; 4],
	/// 해칭 무늬 텍스처. (원본 hatchingTexture, R, G, B, A 가 분포 곡선 네 자리의 무늬, 색 자료가 아니니 is_color_data 를 false 로, 반복으로 짓는다, None 이면 없음)
	/// - 해를 받는 몫 s 를 무늬의 분포 곡선 p(s) 와 hatching_strength 로 섞어 해의 램프 좌표로 쓴다. (s 가 1 이상인 해 쪽은 무늬가 없고 그늘 쪽만 바뀐다)
	/// - 세기가 0 보다 큰 그리기만 기능 비트 hatching 으로 그 셈을 넣은 몸 변형으로 그린다. (언리얼 툰 프로필의 shadow_hatching_pattern_texture, 붕괴3rd 의 Shadow Hatching)
	pub hatching_texture: Option<GlTexture>,
	/// 해칭 무늬 UV 배. (원본 hatchingScale, 기본 1, 메인 UV x 배로 무늬를 읽는다, 유한하지 않으면 1)
	pub hatching_scale: f64,
	/// 해칭 세기. (원본 hatchingStrength, 0 ~ 1 로 자름, 기본 1, 0 이면 끔, 유한하지 않으면 1)
	pub hatching_strength: f64,
	/// 해칭 분포 곡선의 R, G, B, A 자리. (원본 hatchingLevels, 해를 받는 몫, 기본 [0.75, 0.5, 0.25, 0], 큰 것부터, 유한하지 않은 칸이 있으면 기본값)
	/// - 자리 사이는 선형으로 섞고 A 자리 아래는 A 다. (언리얼 툰 프로필의 shadow_hatching_distribution_curve)
	pub hatching_levels: [f64; 4],
	/// 시차 배. (원본 parallaxScale, 기본 0 이면 끔, 음수도 받는다, 유한하지 않으면 0)
	/// - 접선 공간 시선의 xy x (높이 - parallax_offset) x 배만큼 메인 UV 를 옮겨 바탕색과 그 뒤의 텍스처를 읽는다. (눈동자를 흰자 안쪽으로 보이게, lilToon 의 視差)
	pub parallax_scale: f64,
	/// 시차 기준 높이. (원본 parallaxOffset, 기본 0.5, 높이가 이 값이면 옮기지 않는다, 유한하지 않으면 0.5)
	pub parallax_offset: f64,
	/// 시차 높이를 컨트롤 텍스처 B 로 읽을지. (원본 isParallaxHeightFromControl, 기본 false 면 높이 1, true 고 control_texture 를 주면 텍셀마다 B)
	pub is_parallax_height_from_control: bool,
	/// 빛남 UV 흐름. (원본 emissionScroll, [u, v] 초당, 기본 [0, 0], 유한하지 않은 칸이 있으면 기본값)
	/// - 흐름, 돌림, 시간 색, 시점 색 가운데 하나라도 준 그리기만 기능 비트 emissionAnimation 으로 그 셈을 넣은 몸 변형으로 그린다. (유니티 툰 셰이더 Emission 의 Animation)
	/// - 시각은 Renderer3D::set_frame_time 의 frame_time 이다.
	pub emission_scroll: [f64; 2],
	/// 빛남 UV 돌림 속도. (원본 emissionRotationSpeed, 초당 라디안, UV 가운데 둘레로, 기본 0, 유한하지 않으면 0)
	pub emission_rotation_speed: f64,
	/// 빛남 흐름과 돌림을 왕복할지. (원본 isEmissionPingPong, 기본 false, true 면 시각 t 대신 1 - |fract(t x 0.5) x 2 - 1| 로, 2 초에 한 번 오갔다 돌아온다)
	pub is_emission_ping_pong: bool,
	/// 빛남 시간 색. (원본 emissionColorShift, sRGB [r, g, b], 기본 흰색, 유한하지 않은 칸이 있으면 기본값)
	/// - 빛남에 mix(1, 색, 0.5 + 0.5 sin(frame_time x 속도)) 를 곱한다. (유니티 툰 셰이더 Emission 의 Color Shift)
	pub emission_color_shift: [f64; 3],
	/// 빛남 시간 색 속도. (원본 emissionColorShiftSpeed, 초당 라디안, 기본 0 이면 끔, 유한하지 않으면 0)
	pub emission_color_shift_speed: f64,
	/// 빛남 시점 색. (원본 emissionViewShift, sRGB [r, g, b], 기본 흰색, 유한하지 않은 칸이 있으면 기본값)
	/// - 빛남에 mix(1, 색, (1 - N.V) x 몫) 을 곱한다. (N 은 노멀 맵 앞의 모형 노멀, 유니티 툰 셰이더 Emission 의 View Shift)
	pub emission_view_shift: [f64; 3],
	/// 빛남 시점 색 몫. (원본 emissionViewShiftAmount, 0 ~ 1 로 자름, 기본 0 이면 끔, 유한하지 않으면 0)
	pub emission_view_shift_amount: f64,
	/// 디졸브가 녹는 차례를 읽는 곳. (원본 dissolveMode, 기본 None 이면 끔, Mask 는 control_texture 의 A, Uv 는 텍스처 좌표, Position 은 모형의 처음 자리)
	/// - 값이 dissolve_amount 보다 작은 곳부터 녹는다. 몸, 껍데기 바깥선, 해와 점광과 스포트라이트의 그림자, 화면 공간 바깥선과 모서리 어둠이 읽는 선의 판이 같은 자리에서 녹는다.
	/// - 디졸브를 켠 그리기만 기능 비트 dissolve 를 넣은 프로그램으로 그린다. (진행 0 은 끈 것과 같다, mesh_material 을 준 그리기는 보지 않는다, lilToon 의 Dissolve)
	pub dissolve_mode: ToonDissolveMode,
	/// 디졸브 진행. (원본 dissolveAmount, 0 ~ 1 로 자름, 기본 0, 1 은 모두 녹는다)
	pub dissolve_amount: f64,
	/// 디졸브 경계 폭. (원본 dissolveEdgeWidth, 0 이상, 기본 0.05, 진행에서 진행 + 폭까지 바탕색을 dissolve_color 쪽으로 섞고 빛남을 더한다)
	pub dissolve_edge_width: f64,
	/// 녹는 경계의 부드러움. (원본 dissolveFeather, 0 이상, 기본 0.01, 남김은 smoothstep(진행 - 부드러움, 진행 + 부드러움, 값), 불투명한 그리기는 0.5 에서 끊고 비치는 그리기는 불투명도에 곱한다)
	pub dissolve_feather: f64,
	/// 디졸브 경계 색. (원본 dissolveColor, sRGB, 기본 흰색, 틴트가 물들이지 않는다)
	pub dissolve_color: [f64; 3],
	/// 디졸브 경계 빛남. (원본 dissolveEmission, 선형 배, 0 이상, 기본 1)
	pub dissolve_emission: f64,
	/// 디졸브 원점. (원본 dissolveOrigin, Uv 는 x, y 만, 기본 [0, 0, 0])
	pub dissolve_origin: [f64; 3],
	/// 디졸브 방향. (원본 dissolveDirection, 길이가 값 0 에서 1 까지의 거리, Uv 는 x, y 만, 기본 [0, 1, 0], 길이 0 이면 기본값)
	pub dissolve_direction: [f64; 3],
	/// 디졸브 값에 더하는 값 잡음의 세기. (원본 dissolveNoiseStrength, 0 이상, 기본 0, (잡음 - 0.5) x 세기)
	pub dissolve_noise_strength: f64,
	/// 디졸브 잡음 자리의 배. (원본 dissolveNoiseScale, 기본 8, Mask 와 Uv 는 텍스처 좌표, Position 은 모형 자리에 곱한다)
	pub dissolve_noise_scale: f64,
	/// 해 그림자 판의 캐릭터 칸에도 드리울지. (기본 false, ShadowMap::set_character_shadow_enabled, ToonDrawQueue::draw_shadows 만 읽는다, casts_shadow 와 상관없다)
	pub casts_character_shadow: bool,
	/// 캐릭터 칸의 그림자까지 받을지. (기본 false, 장면 칸과 캐릭터 칸 가운데 더 어두운 쪽, receives_shadow 가 false 면 둘 다 받지 않는다)
	pub receives_character_shadow: bool,
	/// 그림자 꿰뚫음 계수. (1 / 월드 거리, 0 이상, 기본 0 이면 끔, 받는 몫은 exp(-계수 x 가린 두께), LitMaterial 그리기에 0 이면 재질의 값)
	pub shadow_extinction: f64,
	/// 껍데기 바깥선 색. (sRGB 와 알파, None 이면 렌더러의 set_outline_color)
	pub outline_color: Option<[f64; 4]>,
	/// 껍데기 바깥선 굵기 배. (지은 굵기에 곱한다)
	pub outline_width_scale: f64,
	/// 껍데기 바깥선을 카메라에서 먼 쪽으로 밀 거리. (월드 길이, 몸 앞으로 비치지 않게, 유니티 툰 셰이더의 Offset Z 꼴)
	pub outline_offset_z: f64,
	/// 껍데기 점마다의 깊이 밀기에 곱할 배. (원본 outlineVertexDepthScale, 기본 1, 0 이면 끔, 유한하지 않으면 1, 껍데기 깊이 밀기(outline_depth_data)가 있는 모형만, 곱한 값을 outline_offset_z 에 더한다)
	pub outline_vertex_depth_scale: f64,
	/// 바깥선 굵기 텍스처. (원본 outlineWidthTexture, is_color_data false 로 지은 것, 껍데기 점의 UV 에 uv_transform 을 걸어 R 을 굵기 배에 곱한다, None 이면 없음)
	pub outline_width_texture: Option<GlTexture>,
	/// 바깥선 색 텍스처. (원본 outlineColorTexture, 색 자료, 같은 UV 의 rgb 를 선 색에 곱한다, None 이면 없음)
	pub outline_color_texture: Option<GlTexture>,
	/// 몸의 바탕색을 선 색에 섞는 몫. (원본 outlineBaseColorBlend, 0 ~ 1 로 자름, 기본 0 이면 끔, 유한하지 않으면 0)
	pub outline_base_color_blend: f64,
	/// 바탕색을 섞는 방식. (원본 outlineBaseColorMode, 기본 Multiply)
	pub outline_base_color_mode: ToonOutlineBaseColorMode,
	/// Replace 의 바탕색 배. (원본 outlineBaseColorScale, 0 이상, 기본 1, 유한하지 않으면 1)
	pub outline_base_color_scale: f64,
	/// 천사 고리 텍스처. (보기 공간 노멀의 x 와 2 번 UV 의 y 로 읽는 머리카락 반사 띠, None 이면 없음, 유니티 툰 셰이더의 Angel Ring)
	pub angel_ring_texture: Option<GlTexture>,
	/// 천사 고리 색. (선형 배)
	pub angel_ring_color: [f64; 3],
	/// 천사 고리 u 를 화면 가운데 쪽으로 당기는 몫. (0 ~ 0.5, AR_OffsetU)
	pub angel_ring_offset_u: f64,
	/// 천사 고리 v 를 2 번 UV 에서 보기 노멀 쪽으로 옮기는 몫. (0 ~ 1, AR_OffsetV, 기본 0.3)
	pub angel_ring_offset_v: f64,
	/// 천사 고리를 텍스처 알파로 덮을지. (false 면 더한다, ARSampler_AlphaOn)
	pub is_angel_ring_alpha: bool,
	/// 모프 타깃 가중치. (타깃 차례의 수 배열, None 이면 모형의 기본 가중치 ToonMesh::get_morph_weights, 원본 morphWeights)
	pub morph_weights: Option<&'a [f32]>,
	/// 화면 공간 바깥선의 선 번호. (ToonDrawQueue 가 선의 판에 그릴 때, None 이면 담은 차례 + 1)
	pub line_id: Option<u32>,
	/// 화면 공간 바깥선을 낼지. (false 면 선은 내지 않고 뒤의 선만 가린다)
	pub has_screen_outline: bool,
	/// 화면 공간 꺾임 선을 낼지.
	pub has_crease_line: bool,
	/// 후처리 깊이 림의 세기. (0 ~ 1, 기본 1, ToonDrawQueue 가 선 번호에 건다, PostProcessStack::set_depth_rim)
	pub depth_rim_strength: f64,
	/// 화면 공간 반사를 섞는 몫. (0 ~ 1, 기본 None 이면 LitMaterial 은 금속과 거칠기로 정하고 그 밖은 0, ToonDrawQueue 가 선 번호에 건다, PostProcessStack::set_screen_reflection)
	pub screen_reflection: Option<f64>,
	/// 모형 행렬 앞에 거는 f64 월드 옮김. ([x, y, z], None 이면 없음, 월드 = 옮김 x 모형 행렬, 큰 좌표의 자리를 f32 행렬 밖에 든다, 원본 worldOffset)
	pub world_offset: Option<[f64; 3]>,
	/// 장면 빛의 라이트맵 목록(LightEnvironment::set_lightmaps)의 자리. (None 이면 받지 않는다, 인스턴스 그리기는 물체마다 자리가 달라 받지 않고, 받는 그리기는 자동 인스턴싱으로 묶지 않는다, 유니티 lightmapIndex, 원본 lightmapIndex)
	pub lightmap_index: Option<usize>,
	/// 그 라이트맵 안의 자리. ([u 배, v 배, u 옮김, v 옮김], 굽는 도구가 물체마다 정한 값을 LightmapBake::read_draw_options 가 준다, 유니티 lightmapScaleOffset, 원본 lightmapScaleOffset)
	pub lightmap_scale_offset: [f64; 4],
	/// 굽는 장면에 드는 물체인지. (LightBakeScene 이 읽는다, 유니티 Contribute GI, 원본 isLightmapStatic)
	pub is_lightmap_static: bool,
	/// 장면 빛의 프로브를 고를 월드 자리. (None 이면 모형의 경계 구 가운데, 여러 모형으로 나뉜 캐릭터에 같은 자리를 주면 모든 부위가 같은 프로브를 받는다, 유니티 Anchor Override, 원본 probeAnchor)
	pub probe_anchor: Option<[f64; 3]>,
	/// 면 버리기. (None 이면 재질의 것(MaterialBase::set_cull_mode), 재질도 없으면 Back, Off 는 양면, Front 는 뒷면만, glTF doubleSided, 원본 cullMode)
	/// - 몸과 해, 점광, 가짜 그림자, 앞머리 그림자와 선의 판(화면 공간 바깥선, 모서리 어둠, 깊이 림, 화면 공간 반사)이 같이 따르고 뒷면의 노멀은 보이는 쪽으로 뒤집는다. 바깥선 껍데기는 이 값과 상관없이 껍데기의 뒷면만 그린다.
	/// - mesh_material 을 준 그리기도 이 값이 재질의 것보다 먼저다. 값이 다른 그리기는 자동 인스턴싱으로 묶지 않는다.
	pub cull_mode: Option<CullMode>,
	/// 바탕 텍스처의 알파를 불투명도에 곱하지 않을지. (기본 false, glTF OPAQUE, 투명한 판에 그려도 알파가 1 이고 alpha 로 흐려도 고르게 비친다, alpha_cutoff 를 주거나 blend_mode 를 Alpha 밖으로 정하면 읽는다, 원본 isAlphaIgnored)
	pub is_alpha_ignored: bool,
}

//==============================================================================
/// 그림자만 드리우는 꼴 풀기. (is_shadow_only 면 몸과 바깥선을 끈다, 아니면 그대로, 원본 writeDrawState)
//==============================================================================
pub(crate) fn resolve_shadow_only_options(options: ToonDrawOptions) -> ToonDrawOptions {
	if options.is_shadow_only {
		ToonDrawOptions { has_outline: false, is_body_drawn: false, ..options }
	}
	else {
		options
	}
}

impl Default for ToonDrawOptions<'_> {
	//==============================================================================
	/// 기본값. (원본의 기본 꼴과 같다)
	//==============================================================================
	fn default() -> Self {
		ToonDrawOptions {
			tint_color: [1.0; 4],
			alpha: 1.0,
			mesh_material: None,
			joint_matrices: None,
			has_outline: true,
			is_culled: true,
			casts_shadow: true,
			is_shadow_only: false,
			is_body_drawn: true,
			tint_amount: None,
			glow_scale: 1.0,
			color_scale: 1.0,
			emissive_color: [0.0; 3],
			emissive_intensity: 1.0,
			base_color_texture: None,
			emissive_texture: None,
			uv_transform: [0.0, 0.0, 1.0, 1.0],
			decal_texture: None,
			decal_color: [1.0; 3],
			decal_emission: 0.0,
			decal_uv_transform: [0.0, 0.0, 1.0, 1.0],
			alpha_cutoff: 0.0,
			lod_fade: 1.0,
			blend_mode: ToonBlendMode::Alpha,
			stencil_state: None,
			depth_compare: None,
			depth_write: None,
			render_queue: -1,
			is_fake_shadow: false,
			fake_shadow_color: FAKE_SHADOW_COLOR,
			fake_shadow_offset: FAKE_SHADOW_OFFSET,
			fake_shadow_direction: FAKE_SHADOW_DIRECTION,
			is_hair_shadow_caster: false,
			receives_hair_shadow: false,
			soft_edge: 0.0,
			is_mirrored: None,
			index_start: 0,
			index_count: 0,
			outline_index_start: 0,
			outline_index_count: 0,
			material: None,
			textures: &[],
			on_before_draw: None,
			light_set: None,
			group: None,
			is_depth_prepassed: false,
			is_drawn_after_post_process: false,
			receives_shadow: true,
			shade_offset: 0.0,
			specular_scale: 1.0,
			rim_scale: 1.0,
			normal_texture: None,
			normal_scale: 1.0,
			box_projection_scale: 0.0,
			minimum_brightness: 0.0,
			maximum_brightness: 0.0,
			mask_texture: None,
			shade_grade_strength: 0.0,
			shade_color_texture: None,
			shade_color_blend: ToonShadeColorBlend::Multiply,
			face_shadow_texture: None,
			face_forward: FACE_FORWARD,
			face_right: FACE_RIGHT,
			face_shadow_softness: 0.02,
			hair_highlight_color: [1.0; 3],
			hair_highlight_strength: 0.0,
			hair_highlight_exponent: 80.0,
			hair_highlight_shift: 0.1,
			hair_highlight_secondary_color: [1.0, 0.9, 0.8],
			hair_highlight_secondary_strength: 0.0,
			hair_highlight_secondary_exponent: 20.0,
			hair_highlight_secondary_shift: -0.1,
			hair_highlight_feather: 0.1,
			hair_tangent_axis: ToonHairTangentAxis::V,
			hair_shift_texture: None,
			control_texture: None,
			hair_shift_scale: 0.0,
			vertex_shade_offset_channel: None,
			vertex_shade_offset_scale: 1.0,
			vertex_diffuse_channel: None,
			vertex_diffuse_strength: 1.0,
			sun_direction_override: None,
			sun_direction_space: ToonSunDirectionSpace::Object,
			sun_direction_blend: ToonSunDirectionBlend::Replace,
			ramp_row: 0,
			ramp_row_from_control: false,
			specular_ramp_offset_strength: 0.0,
			matcap_texture: None,
			matcap_strength: 1.0,
			matcap_blend: ToonMatcapBlend::Multiply,
			matcap_blur: 0.0,
			matcap_uv_scale: 1.0,
			matcap_uv_rotation: 0.0,
			is_matcap_roll_stabilized: false,
			is_matcap_mask_inverted: false,
			matcap_normal_texture: None,
			matcap_normal_scale: 1.0,
			matcap_normal_uv_transform: [0.0, 0.0, 1.0, 1.0],
			hatching_texture: None,
			hatching_scale: 1.0,
			hatching_strength: 1.0,
			hatching_levels: HATCHING_LEVELS,
			parallax_scale: 0.0,
			parallax_offset: 0.5,
			is_parallax_height_from_control: false,
			emission_scroll: [0.0, 0.0],
			emission_rotation_speed: 0.0,
			is_emission_ping_pong: false,
			emission_color_shift: [1.0; 3],
			emission_color_shift_speed: 0.0,
			emission_view_shift: [1.0; 3],
			emission_view_shift_amount: 0.0,
			dissolve_mode: ToonDissolveMode::None,
			dissolve_amount: 0.0,
			dissolve_edge_width: 0.05,
			dissolve_feather: 0.01,
			dissolve_color: [1.0; 3],
			dissolve_emission: 1.0,
			dissolve_origin: [0.0; 3],
			dissolve_direction: [0.0, 1.0, 0.0],
			dissolve_noise_strength: 0.0,
			dissolve_noise_scale: 8.0,
			casts_character_shadow: false,
			receives_character_shadow: false,
			shadow_extinction: 0.0,
			outline_color: None,
			outline_width_scale: 1.0,
			outline_offset_z: 0.0,
			outline_vertex_depth_scale: 1.0,
			outline_width_texture: None,
			outline_color_texture: None,
			outline_base_color_blend: 0.0,
			outline_base_color_mode: ToonOutlineBaseColorMode::Multiply,
			outline_base_color_scale: 1.0,
			angel_ring_texture: None,
			angel_ring_color: [1.0; 3],
			angel_ring_offset_u: 0.0,
			angel_ring_offset_v: 0.3,
			is_angel_ring_alpha: false,
			morph_weights: None,
			line_id: None,
			has_screen_outline: true,
			has_crease_line: true,
			depth_rim_strength: 1.0,
			screen_reflection: None,
			world_offset: None,
			lightmap_index: None,
			lightmap_scale_offset: [1.0, 1.0, 0.0, 0.0],
			is_lightmap_static: false,
			probe_anchor: None,
			cull_mode: None,
			is_alpha_ignored: false,
		}
	}
}

//==============================================================================
/// 꼴 글로 보이기. (콜백은 있는지만)
//==============================================================================
impl std::fmt::Debug for ToonDrawOptions<'_> {
	//==============================================================================
	/// 디버그 출력. (GL 객체는 이름만)
	//==============================================================================
	fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		formatter.debug_struct("ToonDrawOptions")
			.field("tint_color", &self.tint_color)
			.field("alpha", &self.alpha)
			.field("has_joint_matrices", &self.joint_matrices.is_some())
			.field("has_morph_weights", &self.morph_weights.is_some())
			.field("has_outline", &self.has_outline)
			.field("is_culled", &self.is_culled)
			.field("casts_shadow", &self.casts_shadow)
			.field("is_shadow_only", &self.is_shadow_only)
			.field("casts_character_shadow", &self.casts_character_shadow)
			.field("is_body_drawn", &self.is_body_drawn)
			.field("tint_amount", &self.tint_amount)
			.field("glow_scale", &self.glow_scale)
			.field("color_scale", &self.color_scale)
			.field("emissive_color", &self.emissive_color)
			.field("emissive_intensity", &self.emissive_intensity)
			.field("blend_mode", &self.blend_mode)
			.field("stencil_state", &self.stencil_state)
			.field("depth_compare", &self.depth_compare)
			.field("depth_write", &self.depth_write)
			.field("render_queue", &self.render_queue)
			.field("is_fake_shadow", &self.is_fake_shadow)
			.field("fake_shadow_color", &self.fake_shadow_color)
			.field("fake_shadow_offset", &self.fake_shadow_offset)
			.field("fake_shadow_direction", &self.fake_shadow_direction)
			.field("is_hair_shadow_caster", &self.is_hair_shadow_caster)
			.field("receives_hair_shadow", &self.receives_hair_shadow)
			.field("soft_edge", &self.soft_edge)
			.field("is_mirrored", &self.is_mirrored)
			.field("index_start", &self.index_start)
			.field("index_count", &self.index_count)
			.field("material", &self.material.map(|material| material.get_id()))
			.field("mesh_material", &self.mesh_material.map(|mesh_material| mesh_material.get_material_base().get_id()))
			.field("texture_count", &self.textures.len())
			.field("has_on_before_draw", &self.on_before_draw.is_some())
			.field("light_set", &self.light_set.map(|light_set| light_set.get_id()))
			.field("group", &self.group)
			.field("is_depth_prepassed", &self.is_depth_prepassed)
			.field("is_drawn_after_post_process", &self.is_drawn_after_post_process)
			.field("world_offset", &self.world_offset)
			.finish()
	}
}

//==============================================================================
/// 인스턴스 하나. (모형 행렬과 틴트, 틴트의 알파는 바깥선에도 곱한다)
/// - emissive_color 는 그 인스턴스에 더하는 빛남 sRGB(None 이면 없음, 명암과 무늬 위에 더해 그 인스턴스만 밝힌다), emissive_intensity 는 빛남의 선형 배(원본 기본 1)다.
///   모형 행렬은 아핀으로 읽는다. (TOON_INSTANCE_FLOAT_COUNT 머리말, 빛남은 행렬의 아래 줄에 싣는다)
/// - line_id 는 ToonScreenOutline::draw_mesh_instanced 가 읽는 이 인스턴스의 선 번호다. (원본 lineId, None 이면 공통 번호, ToonRenderer 는 읽지 않는다)
/// - world_offset 은 이 인스턴스의 f64 월드 옮김이다. (원본 worldOffset, None 이면 그리기 꼴의 ToonDrawOptions::world_offset)
///
/// # 예제
/// 같은 바위 스무 개를 인스턴스마다 다른 틴트로
/// ```rust,no_run
/// use vanilla::{Matrix4, ToonDrawOptions, ToonInstance, ToonMesh, ToonRenderer};
///
/// fn draw_rocks(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, mesh: &ToonMesh, view_projection_matrix: &Matrix4) {
/// 	let instance_list: Vec<ToonInstance> = (0..20).map(|index| {
/// 		let shade = 0.6 + (index % 5) as f64 * 0.1;
/// 		ToonInstance {
/// 			model_matrix: Matrix4::create_translation((index % 5) as f64 * 1.5, 0.0, (index / 5) as f64 * 1.5),
/// 			tint_color: [shade, shade, shade, 1.0],
/// 			..ToonInstance::default()
/// 		}
/// 	}).collect();
/// 	renderer.begin_frame(gl, view_projection_matrix);
/// 	renderer.draw_mesh_instanced(gl, mesh, &instance_list, ToonDrawOptions::default());
/// 	renderer.end_frame(gl);
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug)]
pub struct ToonInstance {
	/// 모형 행렬.
	pub model_matrix: Matrix4,
	/// 틴트 색. ([r, g, b, a] sRGB, 알파는 바깥선에도 곱한다)
	pub tint_color: [f64; 4],
	/// 화면 공간 바깥선의 선 번호. (None 이면 공통 번호, ToonRenderer 는 읽지 않는다)
	pub line_id: Option<u32>,
	/// 더하는 빛남 색. ([r, g, b] sRGB, None 이면 빛남 없음)
	pub emissive_color: Option<[f64; 3]>,
	/// 빛남의 선형 배. (원본 기본 1, emissive_color 가 None 이면 읽지 않는다)
	pub emissive_intensity: f64,
	/// 모형 행렬 앞에 거는 f64 월드 옮김. ([x, y, z], None 이면 그리기 꼴의 world_offset)
	pub world_offset: Option<[f64; 3]>,
}

impl Default for ToonInstance {
	//==============================================================================
	/// 기본값. (원본의 기본 꼴과 같다)
	//==============================================================================
	fn default() -> Self {
		ToonInstance { model_matrix: Matrix4::create_identity(), tint_color: [1.0, 1.0, 1.0, 1.0], line_id: None, emissive_color: None, emissive_intensity: 1.0, world_offset: None }
	}
}

//==============================================================================
/// 받을 그림자. (깊이 텍스처, 빛의 보기와 투영, 해상도, 세기 0 ~ 1)
//==============================================================================
#[derive(Clone, Debug)]
struct ToonShadowInput {
	/// 받은 판. (판과 나눠 드는 값, 바뀐 것을 begin_frame 이 알아본다, 원본은 받은 객체를 든다)
	/// - 깊이 텍스처와 행렬로 받은 것은 None 이다.
	shadow_map: Option<ReceivedShadowMap>,
	/// 읽은 때의 받는 값 번호. (ReceivedShadowValues::version, 다르면 다시 읽는다)
	received_version: u64,
	depth_texture: GlTexture,
	/// 깊이를 마지막으로 그린 때의 빛 행렬.
	light_view_projection_matrix: Matrix4,
	/// f64 로 든 광원 행렬의 바탕. (카메라 상대 렌더링의 그림자 행렬)
	light_basis: LightBasis,
	resolution: i32,
	strength: f64,
	/// 맵의 깊이와 노멀 치우침. (텍셀 단위, 거르기가 바뀌면 bias 를 다시 셈한다)
	depth_bias: f64,
	normal_bias: f64,
	/// PCSS 빛 각반지름. (라디안, ShadowMap::get_light_angular_radius)
	light_angular_radius: f64,
	/// 셰이더 shadowBias 의 값. (read_shadow_bias, 반지름은 거르기를 따른다)
	bias: [f64; 4],
	/// 셰이더 shadowFilterSettings 의 값. (read_shadow_filter_settings)
	filter_settings: [f64; 4],
	/// 캐릭터 칸. (칸이 있는 판만, 장면 칸과 같은 꼴로 그 칸의 행렬과 텍셀 크기를 쥔다, 원본 characterInput)
	character_input: Option<ToonCharacterShadowInput>,
	/// 캐릭터 칸의 행렬과 그 바탕. (깊이를 마지막으로 그린 때의 것)
	character_light_view_projection_matrix: Matrix4,
	character_light_basis: LightBasis,
	/// 장면 칸의 텍셀 하나. (판이면 1 / 해상도, 깊이 텍스처로 받은 것은 받은 값)
	texel_size: f64,
	/// 깊이 텍스처와 행렬로 받은 것인지. (행렬이 이미 렌더 원점을 뺀 점을 받는 것이다, write_texture_shadow_input)
	is_texture: bool,
	/// 받을 그림자가 없어 빈 텍스처를 받는 것인지. (세기 0, 그림자를 켜고 끌 때 프로그램을 새로 짓지 않게)
	is_empty: bool,
}

impl ToonShadowInput {
	//==============================================================================
	/// 받은 판의 값 읽기. (원본 writeShadowInputValues, 받을 때와 판의 값이 바뀐 begin_frame)
	//==============================================================================
	fn new(shadow_map: &ReceivedShadowMap, strength: f64, shadow_filter: ShadowFilter) -> ToonShadowInput {
		let target = shadow_map.target.get();
		let received = shadow_map.received.borrow();
		let light_view_projection_matrix = received.light.light_view_projection_matrix;
		let character_light_view_projection_matrix = received.character_light.light_view_projection_matrix;
		let resolution = target.resolution;
		let depth_bias = received.depth_bias;
		let normal_bias = received.normal_bias;
		let light_angular_radius = received.light_angular_radius;
		ToonShadowInput {
			shadow_map: Some(shadow_map.clone()),
			received_version: received.version,
			depth_texture: target.depth_texture,
			light_view_projection_matrix,
			light_basis: received.light.light_basis,
			resolution,
			strength,
			depth_bias,
			normal_bias,
			light_angular_radius,
			bias: read_shadow_bias(&light_view_projection_matrix, resolution, depth_bias, normal_bias, read_shadow_filter_radius(shadow_filter)),
			filter_settings: read_shadow_filter_settings(&light_view_projection_matrix, resolution, shadow_filter, light_angular_radius),
			character_input: read_character_shadow_input(&target, &character_light_view_projection_matrix, depth_bias, normal_bias, shadow_filter, light_angular_radius),
			character_light_view_projection_matrix,
			character_light_basis: received.character_light.light_basis,
			texel_size: 1.0 / resolution.max(1) as f64,
			is_texture: false,
			is_empty: false,
		}
	}

	//==============================================================================
	/// 깊이 텍스처와 행렬로 짓기. (write_texture_shadow_input, 텍스처 전체가 칸 하나, 카메라 상대 패스의 행렬도 받은 그대로라 바탕은 쓰지 않는다)
	//==============================================================================
	fn new_texture(depth_texture: GlTexture, light_elements: [f32; 16], texel_size: f64, light_angular_radius: f64, strength: f64, is_empty: bool, shadow_filter: ShadowFilter) -> ToonShadowInput {
		let light_view_projection_matrix = Matrix4 { elements: light_elements };
		let resolution = (1.0 / texel_size.max(1e-6)).round() as i32;
		let light_basis = LightBasis { projection_matrix: light_view_projection_matrix, rotation: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], translation: [0.0; 3], focus_position: [0.0; 3] };
		ToonShadowInput {
			shadow_map: None,
			received_version: 0,
			depth_texture,
			light_view_projection_matrix,
			light_basis,
			resolution,
			strength,
			depth_bias: DEFAULT_SHADOW_DEPTH_BIAS,
			normal_bias: DEFAULT_SHADOW_NORMAL_BIAS,
			light_angular_radius,
			bias: read_shadow_bias(&light_view_projection_matrix, resolution, DEFAULT_SHADOW_DEPTH_BIAS, DEFAULT_SHADOW_NORMAL_BIAS, read_shadow_filter_radius(shadow_filter)),
			filter_settings: read_shadow_filter_settings(&light_view_projection_matrix, resolution, shadow_filter, light_angular_radius),
			character_input: None,
			character_light_view_projection_matrix: light_view_projection_matrix,
			character_light_basis: light_basis,
			texel_size,
			is_texture: true,
			is_empty,
		}
	}
}

//==============================================================================
/// 받을 그림자의 캐릭터 칸. (원본 shadowInput.characterInput)
//==============================================================================
#[derive(Clone, Copy, Debug)]
struct ToonCharacterShadowInput {
	resolution: i32,
	/// 셰이더 characterShadowBias 의 값. (read_shadow_bias)
	bias: [f64; 4],
	/// 셰이더 characterShadowFilterSettings 의 값. (read_shadow_filter_settings)
	filter_settings: [f64; 4],
	/// 셰이더 sceneShadowRegion, characterShadowRegion 의 값. (ShadowTarget::read_shadow_regions)
	regions: [[f64; 4]; 2],
}

//==============================================================================
/// 툰 렌더러의 프레임 통계. (FrameStatistics3D 의 다른 이름, get_frame_statistics 의 결과)
//==============================================================================
pub type ToonFrameStatistics = FrameStatistics3D;

//==============================================================================
/// 보기와 투영에서 읽은 카메라. (FrameCamera3D 의 다른 이름, read_frame_camera 와 get_frame_camera 의 결과)
//==============================================================================
pub type ToonFrameCamera = FrameCamera3D;

//==============================================================================
/// 받을 점광과 스포트라이트 그림자. (ShadowAtlas 에서 읽은 값)
//==============================================================================
struct ToonLocalShadowInput {
	/// 받은 아틀라스. (아틀라스와 나눠 드는 값, 바뀐 것을 begin_frame 이 알아본다, 원본은 받은 객체를 든다)
	shadow_atlas: ReceivedShadowAtlas,
	/// 읽은 때의 받는 값 번호. (ReceivedAtlasValues::version, 다르면 다시 읽는다)
	received_version: u64,
	depth_texture: GlTexture,
	/// 깊이를 마지막으로 그린 때의 빛.
	light_list: Vec<ShadowAtlasLight>,
	grid_size: f64,
	tile_size: f64,
	texel_size: f64,
	strength: f64,
}

impl ToonLocalShadowInput {
	//==============================================================================
	/// 받은 아틀라스의 값 쓰기. (원본 writeLocalShadowInputValues, 받을 때와 아틀라스의 값이 바뀐 begin_frame, 빛 목록 칸은 다시 쓴다)
	//==============================================================================
	fn write_values(&mut self) {
		let target = self.shadow_atlas.target.get();
		let received = self.shadow_atlas.received.borrow();
		let resolution = target.resolution.max(1) as f64;
		self.received_version = received.version;
		self.depth_texture = target.depth_texture;
		self.light_list.clone_from(&received.light_list);
		self.grid_size = received.grid_size as f64;
		self.tile_size = received.tile_size as f64 / resolution;
		self.texel_size = 1.0 / resolution;
	}
}

// 시험이 세는 올림. (묶음 자리 올림, 블록 버퍼 올림(짓기와 내보낸 자리 다시 쓰기), 블록 bind_buffer_base, 선의 판 묶음 자리 올림, 선의 판 드로 콜)
#[cfg(test)]
thread_local! {
	pub(crate) static UPLOAD_COUNTS: Cell<[u32; 5]> = const { Cell::new([0; 5]) };
}

// 시험이 세는 인스턴스 올림. (인스턴스 배열을 걸러 올린 것, 인스턴스 버퍼를 고친 것)
#[cfg(test)]
thread_local! {
	pub(crate) static INSTANCE_UPLOAD_COUNT: Cell<u32> = const { Cell::new(0) };
}

//==============================================================================
/// 인스턴스 올리기 횟수를 센다. (시험용)
//==============================================================================
#[cfg(test)]
pub(crate) fn count_instance_upload() {
	INSTANCE_UPLOAD_COUNT.with(|count| count.set(count.get() + 1));
}

// 시험이 기능 갈래 변형을 끄고(true) 기본 몸 프로그램으로만 그려 변형 쪽 화면과 견줄 때, 시험이 지은 변형 수를 셀 때.
#[cfg(test)]
thread_local! {
	pub(crate) static DISABLE_FEATURE_VARIANTS: Cell<bool> = const { Cell::new(false) };
	/// 시험이 병렬 컴파일 확장 없이도 맡기는 길로 미리 짓게 할 때.
	pub(crate) static FORCE_DEFERRED_PREWARM: Cell<bool> = const { Cell::new(false) };
	/// 시험이 alpha_cutoff 를 주지 않은 몸에도 버리기 문(alphaTest 갈래)을 둔 채 그릴 때.
	/// - 맥 GL 드라이버는 버리기 문이 없는 몸(이른 깊이 시험)을 프로그램 꼴마다 조금씩 다르게 셈해, 묶음과 낱개, 기본 몸과 변형처럼 프로그램 꼴끼리 화면을 견주는 시험에서 몇 화소가 1 씩 다를 수 있다. 그 시험은 버리기 문을 둔 채 견준다.
	pub(crate) static KEEP_ALPHA_TEST_BRANCH: Cell<bool> = const { Cell::new(false) };
	pub(crate) static BUILT_FEATURE_VARIANTS: Cell<u32> = const { Cell::new(0) };
	/// 시험이 품질 덜기가 지운 갈래를 끈 값으로 몸을 그린 횟수를 셀 때. (덜어 낸 변형을 짓는 동안 대신 그린 기본 몸과 넓힌 변형)
	pub(crate) static MASKED_FALLBACK_DRAWS: Cell<u32> = const { Cell::new(0) };
	/// 시험이 미리 짓기가 GPU 로 명령을 보낸(flush) 횟수를 셀 때.
	pub(crate) static PREWARM_FLUSH_COUNT: Cell<u32> = const { Cell::new(0) };
}

// 시험이 세는 올림 하나 더하기.
#[cfg(test)]
pub(crate) fn count_upload(kind: usize) {
	UPLOAD_COUNTS.with(|counts| {
		let mut list = counts.get();
		list[kind] += 1;
		counts.set(list);
	});
}

//==============================================================================
/// 자동 인스턴싱 묶음 자리. (원본 #batchSlots 의 칸, 값이 같으면 다시 올리지 않는다)
//==============================================================================
struct BatchSlot {
	buffer: GlBuffer,
	values: Vec<f32>,
	count: usize,
	/// 행렬을 다시 올릴 때마다 오르는 번호. (점광을 다시 고를지 가른다)
	serial: u64,
	/// 모형마다의 버텍스 어레이.
	vertex_arrays: Vec<BatchVertexArrays>,
}

//==============================================================================
/// 묶음 자리의 버퍼와 모형 하나를 묶은 버텍스 어레이. (원본 createBatchVertexArrays 의 칸)
//==============================================================================
struct BatchVertexArrays {
	mesh_id: u64,
	body: GlVertexArray,
	outline: Option<GlVertexArray>,
	/// 인스턴스마다의 점광 번호. (점광이 많은 장면에서 처음 그릴 때 짓는다)
	point_lights: Option<InstancePointLights>,
}

impl BatchVertexArrays {
	//==============================================================================
	/// 지우기.
	//==============================================================================
	fn destroy(self, gl: &crate::GlContext) {
		gl.delete_device_vertex_input(self.body);
		if let Some(outline) = self.outline {
			gl.delete_device_vertex_input(outline);
		}
		if let Some(point_lights) = self.point_lights {
			point_lights.destroy(gl);
		}
	}
}

//==============================================================================
/// 점광을 고를 그리기 하나. (원본 applyDrawPointLights 의 draw)
//==============================================================================
struct PointLightDraw<'d> {
	draw_bounds: DrawBounds,
	mesh: &'d ToonMesh,
	model_matrix: &'d Matrix4,
	instance_count: i32,
	instance_buffer: Option<&'d ToonInstanceBuffer>,
	material: Option<&'d MaterialBase>,
	is_culled: bool,
}

//==============================================================================
/// 그리기의 재질 번호. (셰이더를 든 재질이 먼저, 둘 다 없으면 None)
//==============================================================================
pub(crate) fn read_draw_material_id(options: &ToonDrawOptions) -> Option<u32> {
	match options.mesh_material {
		Some(mesh_material) => {
			Some(mesh_material.get_material_base().get_id())
		}
		None => {
			options.material.map(|material| material.get_id())
		}
	}
}

//==============================================================================
/// 그리기의 재질 바탕. (셰이더를 든 재질이 먼저, 둘 다 없으면 None)
//==============================================================================
pub(crate) fn read_draw_material_base<'a>(options: &ToonDrawOptions<'a>) -> Option<&'a MaterialBase> {
	match options.mesh_material {
		Some(mesh_material) => {
			Some(mesh_material.get_material_base())
		}
		None => {
			options.material.map(|material| material.get_material_base())
		}
	}
}

//==============================================================================
/// 그리기의 알파 시험 문턱. (그리기 꼴이 준 것이 먼저, 셰이더를 든 재질이면 재질의 문턱, 0 이면 끔)
//==============================================================================
pub(crate) fn read_draw_alpha_cutoff(options: &ToonDrawOptions) -> f64 {
	match options.mesh_material {
		Some(mesh_material) if options.alpha_cutoff <= 0.0 => {
			mesh_material.read_mesh_alpha_cutoff()
		}
		_ => {
			options.alpha_cutoff
		}
	}
}

//==============================================================================
/// 그리기의 스텐실. (그리기 꼴이 준 것이 먼저, 없으면 재질의 것, 걸 것이 없으면 None, 원본 writeRenderState)
//==============================================================================
pub(crate) fn read_draw_stencil_state(options: &ToonDrawOptions) -> Option<StencilState> {
	StencilState::read_active(options.stencil_state.or_else(|| read_draw_material_base(options).and_then(|material_base| material_base.get_stencil_state())))
}

//==============================================================================
/// 그리기의 깊이 비교. (그리기 꼴이 준 것이 먼저, 없으면 재질의 것, 재질도 없으면 LessEqual, 원본 writeRenderState)
//==============================================================================
pub(crate) fn read_draw_depth_compare(options: &ToonDrawOptions) -> CompareFunction {
	options.depth_compare.unwrap_or_else(|| read_draw_material_base(options).map_or(CompareFunction::LessEqual, |material_base| material_base.get_depth_compare()))
}

//==============================================================================
/// 그리기의 그리기 차례 값. (그리기 꼴이 정한 값, 없으면 재질의 것, 둘 다 정하지 않았으면 -1, 원본 readItemRenderQueue 의 앞부분)
//==============================================================================
pub(crate) fn read_draw_render_queue(options: &ToonDrawOptions) -> i32 {
	let render_queue = read_render_queue_value(options.render_queue);
	if render_queue >= 0 {
		return render_queue;
	}
	read_draw_material_base(options).map_or(-1, |material_base| material_base.get_render_queue())
}

//==============================================================================
/// 그리기의 섞는 방식. (그리기 꼴이 Alpha 고 셰이더를 든 재질이 정했으면 재질의 것)
//==============================================================================
pub(crate) fn read_draw_blend_mode(options: &ToonDrawOptions) -> ToonBlendMode {
	match options.mesh_material {
		Some(mesh_material) if options.blend_mode == ToonBlendMode::Alpha => {
			mesh_material.get_material_base().get_blend_mode().unwrap_or(ToonBlendMode::Alpha)
		}
		_ => {
			options.blend_mode
		}
	}
}

//==============================================================================
/// 그리기의 면 버리기. (원본 readDrawCullMode, 그리기 꼴이 준 것이 먼저, 없으면 재질의 것, 재질도 없으면 Back)
//==============================================================================
pub(crate) fn read_draw_cull_mode(options: &ToonDrawOptions) -> CullMode {
	options.cull_mode.unwrap_or_else(|| read_draw_material_base(options).map_or(CullMode::Back, |material_base| material_base.get_cull_mode()))
}

//==============================================================================
/// 바탕색 텍스처와 꼭짓점 색의 알파를 읽지 않는 그리기인지. (그리기 꼴이나 모형 파일이 불투명으로 정한 재질, 알파 시험을 하거나 섞는 방식을 정한 그리기는 읽는다, 원본 DRAW_STATE_IS_ALPHA_IGNORED)
//==============================================================================
fn is_draw_alpha_ignored(options: &ToonDrawOptions) -> bool {
	let is_ignored = options.is_alpha_ignored || options.mesh_material.is_some_and(|mesh_material| mesh_material.is_mesh_alpha_ignored());
	let is_blended = options.blend_mode != ToonBlendMode::Alpha || options.mesh_material.is_some_and(|mesh_material| mesh_material.get_material_base().get_blend_mode().is_some());
	is_ignored && !is_blended && read_draw_alpha_cutoff(options) <= 0.0
}

//==============================================================================
/// 비치는 그리기인지. (alpha 나 틴트 알파, 재질의 불투명도가 1 보다 작거나 섞는 방식이 Alpha 가 아님, 셰이더를 든 재질이 섞는 방식을 정했으면 Alpha 라도 비친다, 가짜 그림자는 바탕에 곱하니 비치는 것이다)
//==============================================================================
pub(crate) fn is_transparent_draw(options: &ToonDrawOptions) -> bool {
	let is_mesh_transparent = options.mesh_material.is_some_and(|mesh_material| mesh_material.get_opacity() < 1.0 || mesh_material.get_material_base().get_blend_mode().is_some());
	options.alpha < 1.0 || options.tint_color[3] < 1.0 || options.blend_mode != ToonBlendMode::Alpha || is_mesh_transparent || options.is_fake_shadow
}

//==============================================================================
/// 가짜 그림자 프로그램의 갈래. (원본 readFakeShadowVariant, 알파 시험과 디졸브와 텍스처 좌표의 움직임, 그림자 깊이 칸 번호와 같은 비트)
/// - 셰이더를 든 재질의 알파 시험은 엔진의 메시 꼴 셰이더(LitMaterial, UnlitMaterial)만 한다. (게임이 지은 셰이더의 그림자 깊이 글은 모른다)
//==============================================================================
fn read_fake_shadow_variant(options: &ToonDrawOptions) -> u32 {
	let is_alpha_tested = read_draw_alpha_cutoff(options) > 0.0 && options.mesh_material.is_none_or(|mesh_material| read_mesh_overlay_shader(&mesh_material.get_shader()).is_some());
	(if is_alpha_tested { DEPTH_VARIANT_ALPHA_TEST } else { 0 }) | (if read_dissolve_amount(options) > 0.0 { DEPTH_VARIANT_DISSOLVE } else { 0 }) | (if is_alpha_tested && read_uv_motion(options).is_some() { DEPTH_VARIANT_UV_MOTION } else { 0 })
}

//==============================================================================
/// 그림자 깊이 갈래의 재질 낱말. (디졸브와 텍스처 좌표 움직임의 그리기 낱말 비트, 알파 시험뿐이거나 갈래가 없으면 None)
//==============================================================================
fn read_depth_variant_keyword_mask(depth_variant: u32) -> Option<u32> {
	let material_keyword_mask = (if depth_variant & DEPTH_VARIANT_DISSOLVE != 0 { TOON_DRAW_FEATURE_DISSOLVE } else { 0 }) | (if depth_variant & DEPTH_VARIANT_UV_MOTION != 0 { TOON_DRAW_FEATURE_UV_MOTION } else { 0 });
	if material_keyword_mask != 0 { Some(material_keyword_mask) } else { None }
}

//==============================================================================
/// 재질 낱말의 그림자 깊이 갈래. (read_depth_variant_keyword_mask 의 거꾸로)
//==============================================================================
fn read_keyword_mask_depth_variant(material_keyword_mask: Option<u32>) -> u32 {
	let material_keyword_mask = material_keyword_mask.unwrap_or(0);
	(if material_keyword_mask & TOON_DRAW_FEATURE_DISSOLVE != 0 { DEPTH_VARIANT_DISSOLVE } else { 0 }) | (if material_keyword_mask & TOON_DRAW_FEATURE_UV_MOTION != 0 { DEPTH_VARIANT_UV_MOTION } else { 0 })
}

//==============================================================================
/// 갈래가 고르는 패스. (화면 공간 앞머리 그림자 비트가 있으면 HairShadow, 아니면 FakeShadow)
//==============================================================================
fn read_fake_shadow_pass(shadow_variant: u32) -> ShaderPass {
	if shadow_variant & FAKE_SHADOW_VARIANT_HAIR != 0 { ShaderPass::HairShadow } else { ShaderPass::FakeShadow }
}

//==============================================================================
/// 가짜 그림자의 스텐실. (원본 readFakeShadowStencilOperationBits, Equal 에 Keep 이면 통과 연산을 IncrementWrap 으로 바꿔, 그린 자리가 다시 통과하지 않아 겹쳐도 한 번만 어두워진다)
//==============================================================================
fn read_fake_shadow_stencil_state(options: &ToonDrawOptions) -> Option<StencilState> {
	let mut stencil_state = options.stencil_state?;
	if stencil_state.compare == CompareFunction::Equal && stencil_state.pass_operation == StencilOperation::Keep {
		stencil_state.pass_operation = StencilOperation::IncrementWrap;
	}
	StencilState::read_active(Some(stencil_state))
}

//==============================================================================
/// 앞머리 그림자를 받는 그리기의 스텐실. (원본 readHairShadowReceiverStencil, 그리기의 스텐실 견주기만 하고 바꾸지 않는다, 메시 길이면 통과한 자리에 맨 위 비트를 적는다)
/// - 깊이 비교로 보이는 화소만 고르니, 그리기가 스텐실로 가린 자리는 뒤의 것에 덮일 수 있다. 그래서 그리기의 견주기를 다시 한다.
///   견주고 바꾸는 그리기(통과 연산이 Keep 이 아닌 것)는 제가 바꾼 값을 다시 견주게 되니 견주지 않는다.
///
/// # 인자
/// - `options`: 그리기 꼴.
/// - `is_marked`: 메시 길인지. (맨 위 비트를 적는다, 견줄 때는 그 비트를 보지 않는다)
//==============================================================================
fn read_hair_shadow_receiver_stencil(options: &ToonDrawOptions, is_marked: bool) -> Option<StencilState> {
	let tested_state = read_draw_stencil_state(options).filter(|stencil_state| stencil_state.compare != CompareFunction::Always && stencil_state.pass_operation == StencilOperation::Keep);
	if !is_marked {
		return tested_state.map(|stencil_state| StencilState { write_mask: 0, ..stencil_state });
	}
	let low_bits = HAIR_SHADOW_STENCIL_BIT - 1;
	let (reference, compare, read_mask) = tested_state.map_or((0, CompareFunction::Always, 0), |stencil_state| (stencil_state.reference & low_bits, stencil_state.compare, stencil_state.read_mask & low_bits));
	Some(StencilState { reference: reference | HAIR_SHADOW_STENCIL_BIT, compare, pass_operation: StencilOperation::Replace, read_mask, write_mask: HAIR_SHADOW_STENCIL_BIT, ..StencilState::default() })
}

//==============================================================================
/// 가짜 그림자를 밀 월드 옮김. (원본 writeFakeShadowShift, normalize(normalize(해가 나아가는 쪽) + fake_shadow_direction) x fake_shadow_offset, 더한 길이가 0 이면 밀지 않는다)
//==============================================================================
fn read_fake_shadow_shift(options: &ToonDrawOptions, sun_direction: [f64; 3]) -> [f64; 3] {
	let direction = if options.fake_shadow_direction.iter().all(|value| value.is_finite()) { options.fake_shadow_direction } else { FAKE_SHADOW_DIRECTION };
	let offset = if options.fake_shadow_offset.is_finite() { options.fake_shadow_offset } else { FAKE_SHADOW_OFFSET };
	let sun_length = crate::base::trigonometry::hypot_list(&sun_direction);
	let sun_scale = if sun_length > 0.0 { 1.0 / sun_length } else { 0.0 };
	let x = sun_direction[0] * sun_scale + direction[0];
	let y = sun_direction[1] * sun_scale + direction[1];
	let z = sun_direction[2] * sun_scale + direction[2];
	let length = crate::base::trigonometry::hypot_list(&[x, y, z]);
	let scale = if length > 0.000001 { offset / length } else { 0.0 };
	[x * scale, y * scale, z * scale]
}

//==============================================================================
/// 그리기의 바탕색 텍스처. (셰이더를 든 재질이면 재질의 것, 그리기 줄의 정렬과 그림자 캐시가 본다)
//==============================================================================
pub(crate) fn read_draw_base_color_texture(options: &ToonDrawOptions) -> Option<GlTexture> {
	match options.mesh_material {
		Some(mesh_material) => {
			mesh_material.read_mesh_texture_list().into_iter().find(|(uniform_name, _)| uniform_name == "baseColorTexture").and_then(|(_, texture)| texture)
		}
		None => {
			options.base_color_texture
		}
	}
}

//==============================================================================
/// 그리기의 재질 블록 값 쓰기. (툰 꼴로 푼 뒤 셰이더를 든 재질이면 재질이 정하는 칸을 바꾼다, 원본 writeMaterialBlock)
//==============================================================================
fn write_draw_material_block_values(values: &mut [f32], options: &ToonDrawOptions) {
	write_material_block_values(values, options);
	if let Some(mesh_material) = options.mesh_material {
		// 그리기 꼴의 공통 칸(틴트, 빛남, UV 옮김, 색 배, 소프트 엣지)은 그대로 두고 나머지를 재질이 쓴다.
		values[31] = (options.alpha * mesh_material.read_mesh_opacity()) as f32;
		values[40] = read_draw_alpha_cutoff(options) as f32;
		values[41] = if read_draw_blend_mode(options) != ToonBlendMode::Alpha { 1.0 } else { 0.0 };
		mesh_material.write_mesh_material_block(values);
	}
}

//==============================================================================
/// 그리기 꼴의 바깥선 깊이 밀기 배. (원본 DRAW_STATE_OUTLINE_VERTEX_DEPTH_SCALE, 유한하지 않으면 1)
//==============================================================================
fn read_outline_vertex_depth_scale(options: &ToonDrawOptions) -> f64 {
	if options.outline_vertex_depth_scale.is_finite() { options.outline_vertex_depth_scale } else { 1.0 }
}

//==============================================================================
/// 그리기 꼴의 바깥선 바탕색 섞기 몫. (원본 DRAW_STATE_OUTLINE_BASE_COLOR_BLEND, 0 ~ 1 로 자름, 유한하지 않으면 0)
//==============================================================================
fn read_outline_base_color_blend(options: &ToonDrawOptions) -> f64 {
	if options.outline_base_color_blend.is_finite() { options.outline_base_color_blend.clamp(0.0, 1.0) } else { 0.0 }
}

//==============================================================================
/// 그리기 꼴의 바깥선 바탕색 배. (원본 DRAW_STATE_OUTLINE_BASE_COLOR_SCALE, 0 이상, 유한하지 않으면 1)
//==============================================================================
fn read_outline_base_color_scale(options: &ToonDrawOptions) -> f64 {
	if options.outline_base_color_scale.is_finite() { options.outline_base_color_scale.max(0.0) } else { 1.0 }
}

//==============================================================================
/// 그리기 꼴이 켠 바깥선 갈래의 낱말. (원본 DRAW_STATE_OUTLINE_FEATURE_BITS, 굵기 텍스처, 색 텍스처, 바탕색 섞기, 디졸브, 앞의 세 텍스처 갈래를 읽는 그리기의 텍스처 좌표 움직임, 꼭짓점 깊이 밀기는 모형을 보고 그리기가 더한다)
//==============================================================================
fn read_outline_feature_bits(options: &ToonDrawOptions) -> u32 {
	let feature_bits = (if options.outline_width_texture.is_some() { TOON_OUTLINE_FEATURE_WIDTH_TEXTURE } else { 0 }) | (if options.outline_color_texture.is_some() { TOON_OUTLINE_FEATURE_COLOR_TEXTURE } else { 0 }) | (if read_outline_base_color_blend(options) > 0.0 { TOON_OUTLINE_FEATURE_BASE_COLOR } else { 0 }) | (if read_dissolve_amount(options) > 0.0 { TOON_OUTLINE_FEATURE_DISSOLVE } else { 0 });
	let is_uv_moved = read_uv_motion(options).is_some() && feature_bits & (TOON_OUTLINE_FEATURE_WIDTH_TEXTURE | TOON_OUTLINE_FEATURE_COLOR_TEXTURE | TOON_OUTLINE_FEATURE_BASE_COLOR) != 0;
	feature_bits | (if is_uv_moved { TOON_OUTLINE_FEATURE_UV_MOTION } else { 0 })
}

//==============================================================================
/// 그리기가 쓰는 바깥선 갈래 비트. (원본 readOutlineFeatureMask, 바깥선 낱말, 꼭짓점 깊이 밀기는 껍데기 깊이 밀기 버퍼가 있는 모형만, 0 이면 기본 바깥선)
//==============================================================================
pub(crate) fn read_outline_feature_mask(options: &ToonDrawOptions, mesh: &ToonMesh) -> u32 {
	read_outline_feature_bits(options) | (if read_outline_vertex_depth_scale(options) != 0.0 && mesh.outline_depth_buffer.is_some() { TOON_OUTLINE_FEATURE_VERTEX_DEPTH } else { 0 })
}

//==============================================================================
/// 그리기의 그림자 꿰뚫음 계수. (원본 readShadowExtinction, 1 / 월드 거리, 그리기 꼴의 값이 0 보다 크면 그것, 아니면 재질의 것(LitMaterial::set_shadow_extinction), 음수와 유한하지 않은 값은 0 이고 끔)
//==============================================================================
fn read_shadow_extinction(options: &ToonDrawOptions) -> f64 {
	if options.shadow_extinction.is_finite() && options.shadow_extinction > 0.0 {
		return options.shadow_extinction;
	}
	options.mesh_material.map_or(0.0, |mesh_material| mesh_material.read_mesh_shadow_extinction())
}

//==============================================================================
/// 그리기 꼴의 디졸브 진행. (원본 readDissolveAmount, 0 이면 끈 그리기)
//==============================================================================
pub(crate) fn read_dissolve_amount(options: &ToonDrawOptions) -> f64 {
	if options.dissolve_mode == ToonDissolveMode::None { 0.0 } else { ToonDissolve::from_draw_options(options).read_amount() }
}

//==============================================================================
/// 두 낱말의 디졸브 비트를 켜거나 끄기. (원본 applyDissolveFeatureBits, 미리 짓기가 디졸브를 넣은 변형과 뺀 변형을 둘 다 짓는다)
///
/// # 돌려줌
/// (그리기 낱말, 바깥선 낱말). 몸을 그리지 않으면 그리기 낱말은 None 그대로, 바깥선 껍데기를 그리지 않으면 바깥선 낱말은 0.
//==============================================================================
pub(crate) fn apply_dissolve_feature_bits(feature_mask: Option<u32>, outline_feature_mask: u32, is_dissolved: bool, has_outline: bool) -> (Option<u32>, u32) {
	let feature_mask = feature_mask.map(|feature_mask| if is_dissolved { feature_mask | TOON_DRAW_FEATURE_DISSOLVE } else { feature_mask & !TOON_DRAW_FEATURE_DISSOLVE });
	let outline_feature_mask = match (has_outline, is_dissolved) {
		(false, _) => 0,
		(true, true) => outline_feature_mask | TOON_OUTLINE_FEATURE_DISSOLVE,
		(true, false) => outline_feature_mask & !TOON_OUTLINE_FEATURE_DISSOLVE,
	};
	(feature_mask, outline_feature_mask)
}

//==============================================================================
/// 자동 인스턴싱으로 묶을 수 있는 꼴인지. (원본 isSameBatchState, 그리기 줄이 같은 모형, 같은 재질 블록의 이어진 것을 draw_mesh_batch 한 번으로 그린다)
/// - 선 번호, 묶음, 깊이 먼저, 그림자와 앞머리 그림자 드리우기와 받기, 거르기 말고 모든 칸이 같아야 한다. (거르기는 그리기 줄이 하나씩 먼저 한다)
/// - 모프 가중치, 그리기 앞 함수가 있거나 비치는 것(가짜 그림자도), 모형 공간 해 방향 덮기는 묶지 않는다. (그리기마다 다를 수 있다) 뼈대 행렬은 같은 배열일 때만 묶는다. (같은 모형 인스턴스를 여러 자리에, 모두 같은 자세)
///   모프 가중치를 주지 않은 그리기는 같은 모형의 기본 가중치로 그리니 묶는다. (인스턴스가 모두 같은 표정)
//==============================================================================
pub(crate) fn is_same_batch_state(options: &ToonDrawOptions, other: &ToonDrawOptions) -> bool {
	if options.is_fake_shadow || other.is_fake_shadow || options.joint_matrices.map(<[f32]>::as_ptr) != other.joint_matrices.map(<[f32]>::as_ptr) || options.morph_weights.is_some() || options.on_before_draw.is_some() || options.alpha < 1.0 || options.tint_color[3] < 1.0 || options.blend_mode != ToonBlendMode::Alpha {
		return false;
	}
	// 모형 공간 해 방향 덮기는 그리기마다 모형 행렬로 셈하니 묶지 않는다. (묶으면 첫 모형의 행렬로 모두 그린다)
	if read_sun_direction_override(options).is_some() && options.sun_direction_space == ToonSunDirectionSpace::Object {
		return false;
	}
	if other.morph_weights.is_some() || other.on_before_draw.is_some() {
		return false;
	}
	let is_same_reference = |first: Option<*const ()>, second: Option<*const ()>| first == second;
	is_same_reference(options.material.map(|material| material as *const ToonMaterial as *const ()), other.material.map(|material| material as *const ToonMaterial as *const ()))
		&& is_same_reference(options.light_set.map(|light_set| light_set as *const ToonLightSet as *const ()), other.light_set.map(|light_set| light_set as *const ToonLightSet as *const ()))
		&& options.tint_color == other.tint_color
		&& options.alpha == other.alpha
		&& options.has_outline == other.has_outline
		&& options.is_body_drawn == other.is_body_drawn
		&& options.is_shadow_only == other.is_shadow_only
		&& options.tint_amount == other.tint_amount
		&& options.glow_scale == other.glow_scale
		&& options.color_scale == other.color_scale
		&& options.emissive_color == other.emissive_color
		&& options.emissive_intensity == other.emissive_intensity
		&& options.base_color_texture == other.base_color_texture
		&& options.emissive_texture == other.emissive_texture
		&& options.uv_transform == other.uv_transform
		&& options.decal_texture == other.decal_texture
		&& options.decal_color == other.decal_color
		&& options.decal_emission == other.decal_emission
		&& options.decal_uv_transform == other.decal_uv_transform
		&& options.alpha_cutoff == other.alpha_cutoff
		&& read_lod_fade(options.lod_fade) == read_lod_fade(other.lod_fade)
		&& options.blend_mode == other.blend_mode
		&& read_draw_stencil_state(options) == read_draw_stencil_state(other)
		&& read_draw_depth_compare(options) == read_draw_depth_compare(other)
		&& options.depth_write == other.depth_write
		&& read_draw_cull_mode(options) == read_draw_cull_mode(other)
		&& options.is_alpha_ignored == other.is_alpha_ignored
		&& read_render_queue_value(options.render_queue) == read_render_queue_value(other.render_queue)
		&& options.soft_edge == other.soft_edge
		&& options.is_mirrored == other.is_mirrored
		&& options.index_start == other.index_start
		&& options.index_count == other.index_count
		&& options.outline_index_start == other.outline_index_start
		&& options.outline_index_count == other.outline_index_count
		&& options.textures == other.textures
		&& options.receives_shadow == other.receives_shadow
		&& options.receives_character_shadow == other.receives_character_shadow
		&& read_shadow_extinction(options) == read_shadow_extinction(other)
		&& options.shade_offset == other.shade_offset
		&& options.specular_scale == other.specular_scale
		&& options.rim_scale == other.rim_scale
		&& options.normal_texture == other.normal_texture
		&& options.normal_scale == other.normal_scale
		&& options.box_projection_scale == other.box_projection_scale
		&& options.minimum_brightness == other.minimum_brightness
		&& options.maximum_brightness == other.maximum_brightness
		&& options.mask_texture == other.mask_texture
		&& options.shade_grade_strength == other.shade_grade_strength
		&& options.mesh_material.map(|mesh_material| mesh_material.get_material_base().get_id()) == other.mesh_material.map(|mesh_material| mesh_material.get_material_base().get_id())
		&& options.shade_color_texture == other.shade_color_texture
		&& options.shade_color_blend == other.shade_color_blend
		&& options.face_shadow_texture == other.face_shadow_texture
		&& options.face_forward == other.face_forward
		&& options.face_right == other.face_right
		&& options.face_shadow_softness == other.face_shadow_softness
		&& options.hair_highlight_color == other.hair_highlight_color
		&& options.hair_highlight_strength == other.hair_highlight_strength
		&& options.hair_highlight_exponent == other.hair_highlight_exponent
		&& options.hair_highlight_shift == other.hair_highlight_shift
		&& options.hair_highlight_secondary_color == other.hair_highlight_secondary_color
		&& options.hair_highlight_secondary_strength == other.hair_highlight_secondary_strength
		&& options.hair_highlight_secondary_exponent == other.hair_highlight_secondary_exponent
		&& options.hair_highlight_secondary_shift == other.hair_highlight_secondary_shift
		&& options.hair_highlight_feather == other.hair_highlight_feather
		&& options.hair_tangent_axis == other.hair_tangent_axis
		&& options.hair_shift_texture == other.hair_shift_texture
		&& options.control_texture == other.control_texture
		&& options.hair_shift_scale == other.hair_shift_scale
		&& read_vertex_shade_settings(options) == read_vertex_shade_settings(other)
		&& read_sun_direction_override(options) == read_sun_direction_override(other)
		&& options.sun_direction_space == other.sun_direction_space
		&& options.sun_direction_blend == other.sun_direction_blend
		&& options.ramp_row == other.ramp_row
		&& options.ramp_row_from_control == other.ramp_row_from_control
		&& read_specular_ramp_offset_strength(options) == read_specular_ramp_offset_strength(other)
		&& options.matcap_texture == other.matcap_texture
		&& options.matcap_strength == other.matcap_strength
		&& options.matcap_blend == other.matcap_blend
		&& read_matcap_blur(options) == read_matcap_blur(other)
		&& read_matcap_uv_scale(options) == read_matcap_uv_scale(other)
		&& read_matcap_uv_rotation(options) == read_matcap_uv_rotation(other)
		&& options.is_matcap_roll_stabilized == other.is_matcap_roll_stabilized
		&& options.is_matcap_mask_inverted == other.is_matcap_mask_inverted
		&& read_matcap_normal_texture(options) == read_matcap_normal_texture(other)
		&& read_matcap_normal_scale(options) == read_matcap_normal_scale(other)
		&& options.matcap_normal_uv_transform == other.matcap_normal_uv_transform
		&& read_hatching_texture(options) == read_hatching_texture(other)
		&& read_hatching_scale(options) == read_hatching_scale(other)
		&& read_hatching_strength(options) == read_hatching_strength(other)
		&& read_hatching_levels(options) == read_hatching_levels(other)
		&& read_parallax_scale(options) == read_parallax_scale(other)
		&& read_parallax_offset(options) == read_parallax_offset(other)
		&& is_parallax_height_from_control(options) == is_parallax_height_from_control(other)
		&& read_emission_scroll(options) == read_emission_scroll(other)
		&& read_emission_rotation_speed(options) == read_emission_rotation_speed(other)
		&& options.is_emission_ping_pong == other.is_emission_ping_pong
		&& read_emission_color_shift(options) == read_emission_color_shift(other)
		&& read_emission_color_shift_speed(options) == read_emission_color_shift_speed(other)
		&& read_emission_view_shift(options) == read_emission_view_shift(other)
		&& read_emission_view_shift_amount(options) == read_emission_view_shift_amount(other)
		&& ((options.dissolve_mode == ToonDissolveMode::None && other.dissolve_mode == ToonDissolveMode::None) || ToonDissolve::from_draw_options(options).is_same(&ToonDissolve::from_draw_options(other)))
		&& options.outline_color == other.outline_color
		&& options.outline_width_scale == other.outline_width_scale
		&& options.outline_offset_z == other.outline_offset_z
		&& read_outline_vertex_depth_scale(options) == read_outline_vertex_depth_scale(other)
		&& options.outline_width_texture == other.outline_width_texture
		&& options.outline_color_texture == other.outline_color_texture
		&& read_outline_base_color_blend(options) == read_outline_base_color_blend(other)
		&& options.outline_base_color_mode == other.outline_base_color_mode
		&& read_outline_base_color_scale(options) == read_outline_base_color_scale(other)
		&& options.angel_ring_texture == other.angel_ring_texture
		&& options.angel_ring_color == other.angel_ring_color
		&& options.angel_ring_offset_u == other.angel_ring_offset_u
		&& options.angel_ring_offset_v == other.angel_ring_offset_v
		&& options.is_angel_ring_alpha == other.is_angel_ring_alpha
		&& options.has_screen_outline == other.has_screen_outline
		&& options.has_crease_line == other.has_crease_line
}

//==============================================================================
/// 얼굴 그림자 맵의 머리 앞 기본값. (월드)
const FACE_FORWARD: [f64; 3] = [0.0, 0.0, 1.0];
/// 얼굴 그림자 맵의 머리 오른쪽 기본값. (월드)
const FACE_RIGHT: [f64; 3] = [1.0, 0.0, 0.0];

//==============================================================================
/// 단위 벡터. (원본 writeUnitVector, 길이로 나누고 길이가 0 이면 기본 방향)
//==============================================================================
fn read_unit_vector(vector: [f64; 3], fallback: [f64; 3]) -> [f64; 3] {
	let length = (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt();
	let source = if length > 0.0 { vector } else { fallback };
	let scale = if length > 0.0 { 1.0 / length } else { 1.0 };
	[source[0] * scale, source[1] * scale, source[2] * scale]
}

//==============================================================================
/// 그리기가 쓸 모프 가중치. (모형에 모프 타깃이 없거나 가중치가 모두 0 에 가까우면 None, 그 그리기는 모프 없는 프로그램으로 그린다)
/// - 꼴의 morph_weights 를 주지 않으면 모형의 기본 가중치(GLB 의 mesh.weights)를 쓴다.
/// - ToonRenderer, ToonScreenOutline, ToonDrawQueue(그림자 캐시의 드리우개 기록, 미리 짓기)가 같은 것으로 가린다. 가중치는 그릴 때마다 읽는다.
//==============================================================================
pub(crate) fn read_active_morph_weights<'w>(mesh: &'w ToonMesh, morph_weights: Option<&'w [f32]>) -> Option<&'w [f32]> {
	let morph = mesh.morph.as_ref()?;
	let weights = morph_weights.unwrap_or(&mesh.morph_weights);
	let count = weights.len().min(morph.target_count);
	if weights[..count].iter().any(|weight| (weight.abs() as f64) >= MORPH_WEIGHT_EPSILON) {
		return Some(weights);
	}
	None
}

//==============================================================================
/// 머리카락 하이라이트를 켰는지. (원본 isHairHighlightGiven, 두 겹의 세기 가운데 하나라도 0 보다 크면 참)
//==============================================================================
fn is_hair_highlight_given(options: &ToonDrawOptions) -> bool {
	options.hair_highlight_strength > 0.0 || options.hair_highlight_secondary_strength > 0.0
}

//==============================================================================
/// 컨트롤 텍스처 고르기. (원본 readControlTexture, control_texture 를 주었으면 그것, 아니면 hair_shift_texture, 둘 다 없으면 None)
//==============================================================================
fn read_control_texture(options: &ToonDrawOptions) -> Option<GlTexture> {
	options.control_texture.or(options.hair_shift_texture)
}

//==============================================================================
/// 머리카락 하이라이트 이동 배. (원본 readHairShiftScale, 컨트롤 텍스처 R 잡음에 곱하는 값, 0 이면 끔)
/// - control_texture 를 주었으면 hair_shift_scale (기본 0, 수가 아니면 0), 아니면 hair_shift_texture 를 주었을 때 1, 둘 다 없으면 0 이다.
//==============================================================================
fn read_hair_shift_scale(options: &ToonDrawOptions) -> f64 {
	if options.control_texture.is_some() {
		return if options.hair_shift_scale.is_finite() { options.hair_shift_scale } else { 0.0 };
	}
	if options.hair_shift_texture.is_some() { 1.0 } else { 0.0 }
}

//==============================================================================
/// 그늘 경계 옮김 세기. (원본 readShadeGradeStrength, 마스크 텍스처 A 의 (A x 2 - 1) 에 곱해 빛을 받는 몫에 더하는 값, 0 이면 끔)
/// - mask_texture 를 주고 shade_grade_strength 가 0 보다 큰 수일 때 그 값, 아니면 0 이다. (0 이하, 수가 아닌 값은 끔)
//==============================================================================
fn read_shade_grade_strength(options: &ToonDrawOptions) -> f64 {
	if options.mask_texture.is_some() && options.shade_grade_strength.is_finite() && options.shade_grade_strength > 0.0 { options.shade_grade_strength } else { 0.0 }
}

//==============================================================================
/// 밝기 천장. (원본 readMaximumBrightness, 확산 몫을 바탕색 x 이 값 위로 올리지 않는다, 0 이면 끔)
/// - maximum_brightness 가 0 보다 큰 수일 때 그 값, 아니면 0 이다. (0 이하, 수가 아닌 값은 끔)
//==============================================================================
fn read_maximum_brightness(options: &ToonDrawOptions) -> f64 {
	if options.maximum_brightness.is_finite() && options.maximum_brightness > 0.0 { options.maximum_brightness } else { 0.0 }
}

//==============================================================================
/// 꼭짓점 그늘 값. (원본 readVertexShadeOffsetChannel, readVertexShadeOffsetScale, readVertexDiffuseChannel, readVertexDiffuseStrength, 셰이더의 vertexShadeSettings)
/// - x 문턱 채널(0 ~ 3, 끄면 -1), y 문턱 배(유한한 수면 그 값, 아니면 1), z 확산 채널(끄면 -1), w 확산 세기(유한한 수면 0 ~ 1 로 자른 값, 아니면 1)다.
/// - 문턱 채널은 문턱 배가 0 이면, 확산 채널은 확산 세기가 0 이면 끈다.
//==============================================================================
fn read_vertex_shade_settings(options: &ToonDrawOptions) -> [f64; 4] {
	let offset_scale = if options.vertex_shade_offset_scale.is_finite() { options.vertex_shade_offset_scale } else { 1.0 };
	let diffuse_strength = if options.vertex_diffuse_strength.is_finite() { options.vertex_diffuse_strength.clamp(0.0, 1.0) } else { 1.0 };
	let read_channel = |channel: Option<ToonVertexDetailChannel>, is_enabled: bool| match channel {
		Some(channel) if is_enabled => channel.get_index() as f64,
		_ => -1.0,
	};
	[read_channel(options.vertex_shade_offset_channel, offset_scale != 0.0), offset_scale, read_channel(options.vertex_diffuse_channel, diffuse_strength > 0.0), diffuse_strength]
}

//==============================================================================
/// 꼭짓점 그늘을 켰는지. (문턱 채널이나 확산 채널이 켜졌으면 참, 기능 비트 vertexShade)
//==============================================================================
fn is_vertex_shade_given(options: &ToonDrawOptions) -> bool {
	let settings = read_vertex_shade_settings(options);
	settings[0] >= 0.0 || settings[2] >= 0.0
}

//==============================================================================
/// 해 방향 덮기의 방향. (원본 readSunDirectionOverride, 유한한 수 셋이고 길이가 0 보다 크면 그 방향, 아니면 None 끔)
//==============================================================================
fn read_sun_direction_override(options: &ToonDrawOptions) -> Option<[f64; 3]> {
	let direction = options.sun_direction_override?;
	if direction.iter().all(|value| value.is_finite()) && direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2] > 0.0 { Some(direction) } else { None }
}

//==============================================================================
/// 해 방향 덮기의 월드 방향 셈. (원본 writeSunOverrideDirection, 빛이 나아가는 쪽, 길이 1)
/// - 준 방향 d 를 공간대로 월드로 옮긴다: Object 는 모형 행렬의 3x3 x d, View 는 보기 돌림의 전치 x d, World 는 d 그대로.
/// - Replace 는 옮긴 방향을 정규화한 것, Add 는 장면 해 방향(길이 1)에 옮긴 방향을 더해 정규화한 것이다. (준 길이가 덧셈의 무게, Object 면 모형 행렬의 크기도 곱해진다)
/// - 셈한 길이가 0 이면(Add 로 장면 해와 정확히 맞섬) 장면 해 방향이다.
//==============================================================================
fn read_sun_override_direction(direction: [f64; 3], space: ToonSunDirectionSpace, blend: ToonSunDirectionBlend, model_elements: &[f32; 16], view_rotation: &[f32; 9], sun_direction: [f64; 3]) -> [f64; 3] {
	let [x, y, z] = direction;
	let mut world = direction;
	match space {
		ToonSunDirectionSpace::Object => {
			let element = |index: usize| model_elements[index] as f64;
			world = [element(0) * x + element(4) * y + element(8) * z, element(1) * x + element(5) * y + element(9) * z, element(2) * x + element(6) * y + element(10) * z];
		}
		ToonSunDirectionSpace::View => {
			let element = |index: usize| view_rotation[index] as f64;
			world = [element(0) * x + element(1) * y + element(2) * z, element(3) * x + element(4) * y + element(5) * z, element(6) * x + element(7) * y + element(8) * z];
		}
		ToonSunDirectionSpace::World => {}
	}
	let sun_length = crate::base::trigonometry::hypot_list(&sun_direction);
	if blend == ToonSunDirectionBlend::Add && sun_length > 0.0 {
		world = [world[0] + sun_direction[0] / sun_length, world[1] + sun_direction[1] / sun_length, world[2] + sun_direction[2] / sun_length];
	}
	let world_length = crate::base::trigonometry::hypot_list(&world);
	if world_length > 0.000001 {
		[world[0] / world_length, world[1] / world_length, world[2] / world_length]
	}
	else if sun_length > 0.0 {
		[sun_direction[0] / sun_length, sun_direction[1] / sun_length, sun_direction[2] / sun_length]
	}
	else {
		[0.0, -1.0, 0.0]
	}
}

//==============================================================================
/// 머리카락 하이라이트 이동으로 컨트롤 텍스처를 읽는지. (원본 isHairShifted, 머리카락 하이라이트를 켜고 이동 배가 0 이 아니고 읽을 텍스처가 있는 그리기)
//==============================================================================
fn is_hair_shifted(options: &ToonDrawOptions) -> bool {
	is_hair_highlight_given(options) && read_hair_shift_scale(options) != 0.0 && read_control_texture(options).is_some()
}

//==============================================================================
/// 컨트롤 텍스처 G 로 램프 줄을 고르는지. (원본 isRampRowControlled, ramp_row_from_control 이 true 고 control_texture 를 준 그리기)
//==============================================================================
fn is_ramp_row_controlled(options: &ToonDrawOptions) -> bool {
	options.ramp_row_from_control && options.control_texture.is_some()
}

//==============================================================================
/// 컨트롤 텍스처 유닛에 묶을 텍스처. (원본 DRAW_STATE_CONTROL_TEXTURE, 머리카락 하이라이트 이동이나 램프 줄 고르기, 시차 높이를 쓰는 그리기만, 아니면 None)
//==============================================================================
fn read_bound_control_texture(options: &ToonDrawOptions) -> Option<GlTexture> {
	if is_hair_shifted(options) || is_ramp_row_controlled(options) || is_parallax_height_from_control(options) || (options.dissolve_mode == ToonDissolveMode::Mask && options.control_texture.is_some()) { read_control_texture(options) } else { None }
}

//==============================================================================
/// 반사 램프 좌표 옮김 세기. (원본 readSpecularRampOffsetStrength, 유한한 수면 그 값, 음수도 받는다, 아니면 0)
//==============================================================================
fn read_specular_ramp_offset_strength(options: &ToonDrawOptions) -> f64 {
	if options.specular_ramp_offset_strength.is_finite() { options.specular_ramp_offset_strength } else { 0.0 }
}

//==============================================================================
/// 매트캡 흐림. (원본 readMatcapBlur, 밉 단계, 유한하지 않거나 0 이하면 0)
//==============================================================================
fn read_matcap_blur(options: &ToonDrawOptions) -> f64 {
	if options.matcap_blur.is_finite() && options.matcap_blur > 0.0 { options.matcap_blur } else { 0.0 }
}

//==============================================================================
/// 매트캡 UV 배. (원본 readMatcapUvScale, 유한하지 않거나 0 이하면 1)
//==============================================================================
fn read_matcap_uv_scale(options: &ToonDrawOptions) -> f64 {
	if options.matcap_uv_scale.is_finite() && options.matcap_uv_scale > 0.0 { options.matcap_uv_scale } else { 1.0 }
}

//==============================================================================
/// 매트캡 UV 돌림. (원본 DRAW_STATE_MATCAP_UV_ROTATION, 라디안, 유한하지 않으면 0)
//==============================================================================
fn read_matcap_uv_rotation(options: &ToonDrawOptions) -> f64 {
	if options.matcap_uv_rotation.is_finite() { options.matcap_uv_rotation } else { 0.0 }
}

//==============================================================================
/// 매트캡 전용 노멀 맵의 xy 배. (원본 DRAW_STATE_MATCAP_NORMAL_SCALE, 유한하지 않으면 1)
//==============================================================================
fn read_matcap_normal_scale(options: &ToonDrawOptions) -> f64 {
	if options.matcap_normal_scale.is_finite() { options.matcap_normal_scale } else { 1.0 }
}

//==============================================================================
/// 묶을 매트캡 전용 노멀 맵. (원본 DRAW_STATE_MATCAP_NORMAL_TEXTURE, 매트캡 텍스처와 같이 준 그리기만, 아니면 None)
//==============================================================================
fn read_matcap_normal_texture(options: &ToonDrawOptions) -> Option<GlTexture> {
	if options.matcap_texture.is_some() { options.matcap_normal_texture } else { None }
}

//==============================================================================
/// 수 칸 목록. (원본 readFiniteList, 모든 칸이 유한한 수면 그것, 아니면 기본값)
//==============================================================================
fn read_finite_list<const COUNT: usize>(list: [f64; COUNT], default_list: [f64; COUNT]) -> [f64; COUNT] {
	if list.iter().all(|value| value.is_finite()) { list } else { default_list }
}

//==============================================================================
/// 해칭 세기. (원본 readHatchingStrength, 0 ~ 1 로 자름, 유한하지 않으면 1)
//==============================================================================
fn read_hatching_strength(options: &ToonDrawOptions) -> f64 {
	if options.hatching_strength.is_finite() { options.hatching_strength.clamp(0.0, 1.0) } else { 1.0 }
}

//==============================================================================
/// 묶을 해칭 무늬 텍스처. (원본 DRAW_STATE_HATCHING_TEXTURE, 세기가 0 보다 큰 그리기만, 아니면 None)
//==============================================================================
fn read_hatching_texture(options: &ToonDrawOptions) -> Option<GlTexture> {
	if read_hatching_strength(options) > 0.0 { options.hatching_texture } else { None }
}

//==============================================================================
/// 해칭 무늬 UV 배. (원본 DRAW_STATE_HATCHING_SCALE, 유한하지 않으면 1)
//==============================================================================
fn read_hatching_scale(options: &ToonDrawOptions) -> f64 {
	if options.hatching_scale.is_finite() { options.hatching_scale } else { 1.0 }
}

//==============================================================================
/// 해칭 분포 곡선 자리. (원본 DRAW_STATE_HATCHING_LEVELS, 유한하지 않은 칸이 있으면 기본값)
//==============================================================================
fn read_hatching_levels(options: &ToonDrawOptions) -> [f64; 4] {
	read_finite_list(options.hatching_levels, HATCHING_LEVELS)
}

//==============================================================================
/// 시차 배. (원본 readParallaxScale, 유한하지 않으면 0 이라 끔)
//==============================================================================
fn read_parallax_scale(options: &ToonDrawOptions) -> f64 {
	if options.parallax_scale.is_finite() { options.parallax_scale } else { 0.0 }
}

//==============================================================================
/// 시차 기준 높이. (원본 DRAW_STATE_PARALLAX_OFFSET, 유한하지 않으면 0.5)
//==============================================================================
fn read_parallax_offset(options: &ToonDrawOptions) -> f64 {
	if options.parallax_offset.is_finite() { options.parallax_offset } else { 0.5 }
}

//==============================================================================
/// 시차 높이를 컨트롤 텍스처 B 로 읽는지. (원본 DRAW_STATE_IS_PARALLAX_HEIGHT_FROM_CONTROL, 시차를 켜고 is_parallax_height_from_control 이 true 고 control_texture 를 준 그리기)
//==============================================================================
fn is_parallax_height_from_control(options: &ToonDrawOptions) -> bool {
	read_parallax_scale(options) != 0.0 && options.is_parallax_height_from_control && options.control_texture.is_some()
}

//==============================================================================
/// 빛남 UV 흐름. (원본 DRAW_STATE_EMISSION_SCROLL, 유한하지 않은 칸이 있으면 [0, 0])
//==============================================================================
fn read_emission_scroll(options: &ToonDrawOptions) -> [f64; 2] {
	read_finite_list(options.emission_scroll, [0.0, 0.0])
}

//==============================================================================
/// 빛남 UV 돌림 속도. (원본 DRAW_STATE_EMISSION_ROTATION_SPEED, 유한하지 않으면 0)
//==============================================================================
fn read_emission_rotation_speed(options: &ToonDrawOptions) -> f64 {
	if options.emission_rotation_speed.is_finite() { options.emission_rotation_speed } else { 0.0 }
}

//==============================================================================
/// 빛남 시간 색. (원본 DRAW_STATE_EMISSION_COLOR_SHIFT, 유한하지 않은 칸이 있으면 흰색)
//==============================================================================
fn read_emission_color_shift(options: &ToonDrawOptions) -> [f64; 3] {
	read_finite_list(options.emission_color_shift, [1.0; 3])
}

//==============================================================================
/// 빛남 시간 색 속도. (원본 DRAW_STATE_EMISSION_COLOR_SHIFT_SPEED, 유한하지 않으면 0)
//==============================================================================
fn read_emission_color_shift_speed(options: &ToonDrawOptions) -> f64 {
	if options.emission_color_shift_speed.is_finite() { options.emission_color_shift_speed } else { 0.0 }
}

//==============================================================================
/// 빛남 시점 색. (원본 DRAW_STATE_EMISSION_VIEW_SHIFT, 유한하지 않은 칸이 있으면 흰색)
//==============================================================================
fn read_emission_view_shift(options: &ToonDrawOptions) -> [f64; 3] {
	read_finite_list(options.emission_view_shift, [1.0; 3])
}

//==============================================================================
/// 빛남 시점 색 몫. (원본 DRAW_STATE_EMISSION_VIEW_SHIFT_AMOUNT, 0 ~ 1 로 자름, 유한하지 않으면 0)
//==============================================================================
fn read_emission_view_shift_amount(options: &ToonDrawOptions) -> f64 {
	if options.emission_view_shift_amount.is_finite() { options.emission_view_shift_amount.clamp(0.0, 1.0) } else { 0.0 }
}

//==============================================================================
/// 빛남 애니메이션을 쓰는지. (원본 isEmissionAnimated, 흐름, 돌림, 시간 색 속도, 시점 색 몫 가운데 하나라도 준 그리기, 왕복만 준 것은 끈 것)
//==============================================================================
fn is_emission_animated(options: &ToonDrawOptions) -> bool {
	let emission_scroll = read_emission_scroll(options);
	emission_scroll[0] != 0.0 || emission_scroll[1] != 0.0 || read_emission_rotation_speed(options) != 0.0 || read_emission_color_shift_speed(options) != 0.0 || read_emission_view_shift_amount(options) > 0.0
}

//==============================================================================
/// 매트캡 꼴을 쓰는지. (원본 isMatcapTransformed, 매트캡 텍스처가 있고 흐림, UV 배, 돌림, 기울임 고정, 마스크 반전 가운데 하나라도 기본값이 아닌 그리기)
//==============================================================================
fn is_matcap_transformed(options: &ToonDrawOptions) -> bool {
	options.matcap_texture.is_some() && (read_matcap_blur(options) != 0.0 || read_matcap_uv_scale(options) != 1.0 || read_matcap_uv_rotation(options) != 0.0 || options.is_matcap_roll_stabilized || options.is_matcap_mask_inverted)
}

//==============================================================================
/// 빛 낱말의 점광 갈래를 장면 빛 올리기에서 뺄 갈래로. (원본 readRemovedPointParts, Renderer3D::upload_light_environment_uniforms 의 LIGHT_UPLOAD_NO_POINT_*)
//==============================================================================
fn read_removed_point_parts(light_feature_mask: u32) -> u32 {
	let mut parts = 0;
	if light_feature_mask & TOON_LIGHT_FEATURE_POINT_LIGHTS != 0 {
		parts |= LIGHT_UPLOAD_NO_POINT_LIGHTS;
	}
	if light_feature_mask & TOON_LIGHT_FEATURE_POINT_SPOT != 0 {
		parts |= LIGHT_UPLOAD_NO_POINT_SPOT;
	}
	if light_feature_mask & TOON_LIGHT_FEATURE_POINT_DECAY != 0 {
		parts |= LIGHT_UPLOAD_NO_POINT_DECAY;
	}
	if light_feature_mask & TOON_LIGHT_FEATURE_POINT_RANGE != 0 {
		parts |= LIGHT_UPLOAD_NO_POINT_RANGE;
	}
	parts
}

//==============================================================================
/// 품질 덜기가 지운 그리기 갈래를 끈 재질 블록 값 쓰기. (원본 readMaskedMaterialBlock, 그 갈래를 아직 가진 몸 프로그램으로 그릴 때, 덜어 낸 변형과 같은 화면)
/// - 갈래를 켜는 값(TOON_MATERIAL_BLOCK_FEATURE_INDICES, 셰이더의 TOON_USES_* 가 읽는 값)만 0 으로 둔다. 셰이더는 그 갈래를 지운 변형과 같은 셈을 한다.
/// - removed_feature_mask 가 0 이면 write_material_block_values 와 같다.
//==============================================================================
fn write_masked_material_block_values(values: &mut [f32], options: &ToonDrawOptions, removed_feature_mask: u32) {
	write_material_block_values(values, options);
	for (feature_index, index_list) in TOON_MATERIAL_BLOCK_FEATURE_INDICES.iter().enumerate() {
		if removed_feature_mask & TOON_DRAW_FEATURE_BIT_LIST[feature_index] == 0 {
			continue;
		}
		for &index in index_list.iter() {
			values[index] = 0.0;
		}
	}
}

//==============================================================================
/// 재질 블록 값 쓰기. (원본 writeMaterialBlockValues, 그리기 꼴을 ToonDrawMaterial 의 float 76 으로 푼다, 차례는 셰이더의 블록 선언과 같다)
//==============================================================================
fn write_material_block_values(values: &mut [f32], options: &ToonDrawOptions) {
	let is_given = |texture: Option<GlTexture>| if texture.is_some() { 1.0 } else { 0.0 };
	let tint_color = options.tint_color;
	let emissive_color = options.emissive_color;
	let uv_transform = options.uv_transform;
	let decal_uv_transform = options.decal_uv_transform;
	let decal_color = options.decal_color;
	let angel_ring_color = options.angel_ring_color;
	let face_forward = read_unit_vector(options.face_forward, FACE_FORWARD);
	let face_right = read_unit_vector(options.face_right, FACE_RIGHT);
	let hair_highlight_color = options.hair_highlight_color;
	let hair_highlight_secondary_color = options.hair_highlight_secondary_color;
	let list: [f64; MATERIAL_BLOCK_FLOAT_COUNT] = [
		tint_color[0], tint_color[1], tint_color[2], tint_color[3],
		emissive_color[0], emissive_color[1], emissive_color[2], options.emissive_intensity,
		uv_transform[0], uv_transform[1], uv_transform[2], uv_transform[3],
		decal_uv_transform[0], decal_uv_transform[1], decal_uv_transform[2], decal_uv_transform[3],
		decal_color[0], decal_color[1], decal_color[2], options.decal_emission,
		is_given(options.angel_ring_texture), options.angel_ring_offset_u, options.angel_ring_offset_v, if options.is_angel_ring_alpha { 1.0 } else { 0.0 },
		is_given(options.base_color_texture), is_given(options.emissive_texture), is_given(options.decal_texture),
		options.tint_amount.map(|tint_amount| tint_amount.clamp(0.0, 1.0)).unwrap_or(-1.0),
		is_given(options.matcap_texture), options.matcap_strength, if options.matcap_blend == ToonMatcapBlend::Add { 1.0 } else { 0.0 },
		options.alpha,
		angel_ring_color[0], angel_ring_color[1], angel_ring_color[2],
		options.glow_scale,
		options.specular_scale.max(0.0), options.rim_scale.max(0.0),
		options.color_scale,
		options.soft_edge,
		options.alpha_cutoff,
		if options.blend_mode != ToonBlendMode::Alpha { 1.0 } else { 0.0 },
		if options.receives_shadow { 1.0 } else { 0.0 },
		options.shade_offset,
		if is_two_channel_texture(options.normal_texture) { 2.0 } else { is_given(options.normal_texture) }, options.normal_scale, options.box_projection_scale.max(0.0), read_shade_grade_strength(options),
		is_given(options.mask_texture), options.minimum_brightness.max(0.0), is_given(options.shade_color_texture), if options.shade_color_blend == ToonShadeColorBlend::Replace { 1.0 } else { 0.0 },
		face_forward[0], face_forward[1], face_forward[2], options.face_shadow_softness.max(0.0001),
		face_right[0], face_right[1], face_right[2], is_given(options.face_shadow_texture),
		hair_highlight_color[0], hair_highlight_color[1], hair_highlight_color[2], options.hair_highlight_strength.max(0.0),
		hair_highlight_secondary_color[0], hair_highlight_secondary_color[1], hair_highlight_secondary_color[2], options.hair_highlight_secondary_strength.max(0.0),
		options.hair_highlight_exponent.max(0.0001), options.hair_highlight_shift, options.hair_highlight_secondary_exponent.max(0.0001), options.hair_highlight_secondary_shift,
		options.hair_highlight_feather.max(0.0001), if options.hair_tangent_axis == ToonHairTangentAxis::U { 1.0 } else { 0.0 }, if is_hair_highlight_given(options) { read_hair_shift_scale(options) } else { 0.0 }, read_maximum_brightness(options),
	];
	for (value, source) in values.iter_mut().zip(list.iter()) {
		*value = *source as f32;
	}
}

//==============================================================================
/// 셰이더를 든 재질의 프로그램 칸. (마지막에 올린 장면 빛의 번호와 판 번호, 렌더 원점, 빛 꼴)
//==============================================================================
struct MeshProgramEntry {
	program: ShaderProgram,
	light_environment_id: Cell<u32>,
	light_version: Cell<u64>,
	light_origin: Cell<[f64; 3]>,
	is_energy_normalized: Cell<bool>,
	/// 구운 것으로 이미 받아 0 으로 올린 빛의 비트.
	light_baked_mask: Cell<u32>,
	/// 물체마다 고른 점광을 받는 꼴.
	point_light_state: PointLightProgramState,
	/// 마지막에 올린 반사 프로브. (둘의 판 번호, 렌더 원점, 반사 세기)
	reflection_probe_key: Cell<Option<((u64, u64), [f64; 3], f64)>>,
}

//==============================================================================
/// 셰이더를 든 재질의 몸 하나가 쓸 장면 낱말과 그 빛. (ToonRenderer::read_mesh_body_plan)
//==============================================================================
struct MeshBodyPlan {
	scene_keyword_mask: u32,
	indirect_mode: IndirectMode,
	/// 비출 반사 프로브. (받지 않으면 빈 것)
	probe_selection: ReflectionProbeSelection,
	/// 물체의 월드 경계 구. (프로브를 받을 때만)
	probe_sphere: [f64; 4],
	/// 구운 것으로 이미 받은 빛의 비트.
	baked_light_mask: u32,
}

//==============================================================================
/// 프로브를 찍는 동안 적어 둔 렌더러의 값.
//==============================================================================
struct ProbeCaptureState {
	is_hdr_output: bool,
	ambient_occlusion_input: Option<ToonAmbientOcclusionInput>,
	screen_rect: Option<crate::Rect>,
}

//==============================================================================
/// 셰이더의 키워드 비트와 샘플러 유닛 표. (원본 readMeshShaderTable, 셰이더마다 한 번 짓는다, 갖추지 않은 장면 키워드는 0 이라 켜지지 않는다)
//==============================================================================
struct MeshShaderTable {
	shader_id: u32,
	material_keyword_list: Vec<(String, u32)>,
	/// 알파 시험 그림자 깊이가 읽는 텍스처의 키워드. (바탕색과 오파시티, 피부의 머리카락은 정점 셰이더의 흔들림이 자리를 옮기니 그 갈래와 가닥 좌표 텍스처도, 그 키워드가 없는 셰이더는 0)
	alpha_keyword_mask: u32,
	alpha_test: u32,
	encoded_color_texture: u32,
	vertex_color: u32,
	opaque_alpha: u32,
	dissolve: u32,
	base_texture: u32,
	shadow: u32,
	soft_shadow: u32,
	shadow_compare: u32,
	point_lights: u32,
	local_shadow: u32,
	fill_light: u32,
	fog: u32,
	environment_reflection: u32,
	reflection_probe: u32,
	reflection_probe_blending: u32,
	reflection_probe_box_projection: u32,
	lightmap: u32,
	lightmap_direction: u32,
	ambient_occlusion_color: u32,
	reflection_share: u32,
	lightmap_bicubic: u32,
	character_shadow: u32,
	shadow_extinction: u32,
	/// 옛 겉모습 Lit 의 꼴 없는 그리기. (다른 셰이더는 0)
	plain_draw: u32,
	sampler_unit_list: Vec<(String, u32)>,
}

impl MeshShaderTable {
	//==============================================================================
	/// 생성. (재질 텍스처의 유닛은 샘플러 목록 차례로 준다, 그림자와 모서리 어둠은 툰과 같은 유닛)
	//==============================================================================
	fn new(shader: &Shader) -> MeshShaderTable {
		let mut sampler_unit_list = vec![(String::from("shadowTexture"), SHADOW_TEXTURE_UNIT), (String::from("localShadowTexture"), LOCAL_SHADOW_TEXTURE_UNIT), (String::from(TOON_AMBIENT_OCCLUSION_SAMPLER_NAME), AMBIENT_OCCLUSION_TEXTURE_UNIT), (String::from(ENVIRONMENT_REFLECTION_SAMPLER_NAME), ENVIRONMENT_REFLECTION_TEXTURE_UNIT), (String::from(REFLECTION_PROBE_SAMPLER_NAME), REFLECTION_PROBE_TEXTURE_UNIT), (String::from(LIGHTMAP_SAMPLER_NAME), LIGHTMAP_TEXTURE_UNIT), (String::from(LIGHTMAP_DIRECTION_SAMPLER_NAME), LIGHTMAP_DIRECTION_TEXTURE_UNIT)];
		if shader.read_material_keyword_bit(DISSOLVE_KEYWORD) != 0 {
			sampler_unit_list.push((String::from("controlTexture"), CONTROL_TEXTURE_UNIT)); // 디졸브 마스크. (툰과 같은 유닛)
		}
		let mut unit_index = 0;
		for name in shader.read_sampler_name_list(u32::MAX, u32::MAX) {
			if unit_index < MESH_TEXTURE_UNIT_LIST.len() && !sampler_unit_list.iter().any(|(listed_name, _)| listed_name == name) {
				sampler_unit_list.push((String::from(name), MESH_TEXTURE_UNIT_LIST[unit_index]));
				unit_index += 1;
			}
		}
		MeshShaderTable {
			shader_id: shader.get_id(),
			material_keyword_list: shader.get_material_keyword_list().iter().map(|name| (name.clone(), shader.read_material_keyword_bit(name))).collect(),
			alpha_keyword_mask: shader.read_material_keyword_bit("baseTexture") | shader.read_material_keyword_bit("opacityTexture") | shader.read_material_keyword_bit("skinHair") | shader.read_material_keyword_bit("skinLayerNormal"),
			alpha_test: shader.read_material_keyword_bit("alphaTest"),
			encoded_color_texture: shader.read_material_keyword_bit(ENCODED_COLOR_TEXTURE_KEYWORD),
			vertex_color: shader.read_material_keyword_bit(VERTEX_COLOR_KEYWORD),
			opaque_alpha: shader.read_material_keyword_bit(OPAQUE_ALPHA_KEYWORD),
			dissolve: shader.read_material_keyword_bit(DISSOLVE_KEYWORD),
			base_texture: shader.read_material_keyword_bit("baseTexture"),
			shadow: shader.read_scene_keyword_bit("shadow"),
			soft_shadow: shader.read_scene_keyword_bit("softShadow"),
			shadow_compare: shader.read_scene_keyword_bit("shadowCompare"),
			point_lights: shader.read_scene_keyword_bit("pointLights"),
			local_shadow: shader.read_scene_keyword_bit("localShadow"),
			fill_light: shader.read_scene_keyword_bit("fillLight"),
			fog: shader.read_scene_keyword_bit("fog"),
			environment_reflection: shader.read_scene_keyword_bit(ENVIRONMENT_REFLECTION_KEYWORD),
			reflection_probe: shader.read_scene_keyword_bit(REFLECTION_PROBE_KEYWORD),
			reflection_probe_blending: shader.read_scene_keyword_bit(REFLECTION_PROBE_BLENDING_KEYWORD),
			reflection_probe_box_projection: shader.read_scene_keyword_bit(REFLECTION_PROBE_BOX_PROJECTION_KEYWORD),
			lightmap: shader.read_scene_keyword_bit(LIGHTMAP_KEYWORD),
			lightmap_direction: shader.read_scene_keyword_bit(LIGHTMAP_DIRECTION_KEYWORD),
			ambient_occlusion_color: shader.read_scene_keyword_bit(AMBIENT_OCCLUSION_COLOR_KEYWORD),
			reflection_share: shader.read_scene_keyword_bit(REFLECTION_SHARE_KEYWORD),
			lightmap_bicubic: shader.read_scene_keyword_bit(LIGHTMAP_BICUBIC_KEYWORD),
			character_shadow: shader.read_scene_keyword_bit(CHARACTER_SHADOW_KEYWORD),
			shadow_extinction: shader.read_scene_keyword_bit(SHADOW_EXTINCTION_KEYWORD),
			plain_draw: shader.read_scene_keyword_bit(PLAIN_DRAW_KEYWORD),
			sampler_unit_list,
		}
	}

	//==============================================================================
	/// 재질이 켠 키워드의 재질 낱말. (알파 시험은 문턱이 정하니 뺀다)
	/// - 값 그대로 올린 sRGB 색 텍스처는 선형 색 공간에서만 따로 푼다. (감마 색 공간의 셰이더는 원래 푼다)
	//==============================================================================
	fn read_material_keyword_mask(&self, mesh_material: &dyn MeshMaterial, color_space: ColorSpace) -> u32 {
		let material_base = mesh_material.get_material_base();
		let keyword_mask = material_base.read_keyword_mask(self.shader_id, || self.material_keyword_list.iter().filter(|(name, _)| material_base.is_keyword_enabled(name)).fold(0, |mask, (_, bit)| mask | bit) & !(self.alpha_test | self.encoded_color_texture | self.vertex_color | self.opaque_alpha | self.dissolve));
		keyword_mask | if color_space == ColorSpace::Linear && mesh_material.has_mesh_encoded_color_texture() { self.encoded_color_texture } else { 0 }
	}

	//==============================================================================
	/// 셰이더를 든 재질의 그리기 하나의 재질 낱말. (재질이 켠 키워드에 알파 시험, 디졸브, 모형의 꼭짓점 색, 알파 읽지 않기를 더한다, 미리 짓기도 이것으로 짓는다, 원본 readMeshDrawKeywordMask)
	/// - 알파 읽지 않기는 모형 파일이 불투명으로 정한 재질이나 그리기 꼴의 is_alpha_ignored 의 불투명한 몸에만 건다. 그리기 꼴이나 재질이 알파 문턱이나 섞는 방식을 정하면 그 알파를 읽는다. (is_draw_alpha_ignored)
	//==============================================================================
	fn read_draw_keyword_mask(&self, mesh_material: &dyn MeshMaterial, color_space: ColorSpace, is_alpha_tested: bool, is_dissolved: bool, is_alpha_ignored: bool, has_vertex_color: bool) -> u32 {
		let keyword_mask = self.read_material_keyword_mask(mesh_material, color_space) | if has_vertex_color { self.vertex_color } else { 0 } | if is_dissolved { self.dissolve } else { 0 };
		if is_alpha_tested {
			return keyword_mask | self.alpha_test;
		}
		let has_alpha = keyword_mask & (self.base_texture | self.vertex_color) != 0;
		if has_alpha && is_alpha_ignored { keyword_mask | self.opaque_alpha } else { keyword_mask }
	}

	//==============================================================================
	/// 그림자 깊이와 가짜 그림자와 앞머리 그림자의 재질 낱말. (알파 시험이면 알파를 읽는 텍스처와 모형의 꼭짓점 색, 디졸브면 그 비트, 원본 readMeshDepthKeywordMask)
	//==============================================================================
	fn read_depth_keyword_mask(&self, mesh_material: &dyn MeshMaterial, color_space: ColorSpace, is_alpha_tested: bool, is_dissolved: bool, has_vertex_color: bool) -> u32 {
		let dissolve_mask = if is_dissolved { self.dissolve } else { 0 };
		if is_alpha_tested { (self.read_material_keyword_mask(mesh_material, color_space) & self.alpha_keyword_mask) | if has_vertex_color { self.vertex_color } else { 0 } | dissolve_mask } else { dissolve_mask }
	}
}

//==============================================================================
/// 셰이더를 든 재질의 미리 지을 프로그램 하나. (그리기 줄이 담은 것에서 읽는다, 원본 readMeshPrewarmRequests)
//==============================================================================
pub(crate) struct MeshProgramRequest<'a> {
	mesh_material: &'a dyn MeshMaterial,
	instance_layout: Option<&'a ToonInstanceLayout>,
	pass: ShaderPass,
	is_morphed: bool,
	is_lod_faded: bool,
	is_alpha_tested: bool,
	material_keyword_mask: u32,
	scene_keyword_mask: u32,
	indirect_mode: IndirectMode,
}

//==============================================================================
/// 프로그램 하나와 마지막으로 올린 빛 묶음. (Cell 이라 빌린 채 고친다)
//==============================================================================
struct ToonProgramEntry {
	program: ShaderProgram,
	light_set_id: Cell<u32>,
	light_version: Cell<u64>,
	/// 점광 자리를 올린 렌더 원점. (원본 entry.lightOrigin)
	light_origin: Cell<[f64; 3]>,
	/// 빛을 올릴 때 끈 빛 갈래. (원본 entry.lightRemovedMask, upload_light_uniforms)
	light_removed_mask: Cell<u32>,
	/// 구운 것으로 이미 받아 0 으로 올린 빛의 비트.
	light_baked_mask: Cell<u32>,
	/// 물체마다 고른 점광을 받는 꼴.
	point_light_state: PointLightProgramState,
	/// 해 그림자를 날 깊이로 읽는 몸인지. (빛 낱말의 shadowCompare 를 끈 PCSS 변형, 원본 entry.isShadowDepthRead, 그릴 때 비교를 끈 샘플러 객체를 묶는다)
	is_shadow_depth_read: bool,
	/// 이 몸이 지닌 그리기 갈래. (원본 entry.featureMask, 기능 갈래 몸은 그 열쇠의 그리기 낱말, 모든 갈래를 켠 기본 몸은 TOON_DRAW_FEATURE_ALL, 품질 덜기가 지운 갈래를 끌지 가른다)
	feature_mask: u32,
	/// 이 몸이 지닌 빛 갈래. (원본 entry.lightFeatureMask, 기본 몸은 TOON_LIGHT_FEATURE_ALL)
	light_feature_mask: u32,
}

impl ToonProgramEntry {
	//==============================================================================
	/// 프로그램 칸 짓기. (올린 프레임 번호와 빛 묶음은 비운 채로, 모든 갈래를 지닌 몸으로)
	//==============================================================================
	fn new(program: ShaderProgram) -> ToonProgramEntry {
		ToonProgramEntry { program, light_set_id: Cell::new(0), light_version: Cell::new(u64::MAX), light_origin: Cell::new([0.0; 3]), light_removed_mask: Cell::new(0), light_baked_mask: Cell::new(0), point_light_state: PointLightProgramState::default(), is_shadow_depth_read: false, feature_mask: TOON_DRAW_FEATURE_ALL, light_feature_mask: TOON_LIGHT_FEATURE_ALL }
	}
}

//==============================================================================
/// 미리 짓기가 맡긴 칸의 열쇠. (원본 #pendingBuilds 의 열쇠 "번호/번호", "번호/번호/ao", "번호/번호/v비트")
//==============================================================================
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum PendingKey {
	/// (머티리얼 번호, 인스턴스 꼴 번호, 칸 비트) 의 세 프로그램. (칸 비트는 TOON_PROGRAM_SLOT_BITS 가운데 켠 것, 모프와 LOD 교차 페이드)
	Set((u32, u32, u32)),
	/// (머티리얼 번호, 인스턴스 꼴 번호, 칸 비트) 의 모서리 어둠 몸 프로그램.
	AmbientOcclusion((u32, u32, u32)),
	/// (머티리얼 번호, 인스턴스 꼴 번호, 칸 비트), 그림자 깊이 칸 번호(DEPTH_VARIANT_ALPHA_TEST, DEPTH_VARIANT_DISSOLVE, DEPTH_VARIANT_UV_MOTION 의 합) 의 그림자 깊이 갈래 프로그램.
	DepthVariant((u32, u32, u32), u32),
	/// (머티리얼 번호, 인스턴스 꼴 번호, 칸 비트), 바깥선 낱말 의 바깥선 갈래 프로그램.
	OutlineVariant((u32, u32, u32), u32),
	/// (머티리얼 번호, 인스턴스 꼴 번호, 모서리 어둠인지, 그리기 낱말, 빛 낱말) 의 기능 갈래 몸 프로그램.
	Variant((u32, u32, bool, u32, u32)),
	/// (머티리얼 번호, 인스턴스 꼴 번호, 칸 비트), 가짜 그림자 갈래(read_fake_shadow_variant 와 FAKE_SHADOW_VARIANT_HAIR) 의 가짜 그림자나 앞머리 그림자 프로그램. (정점 조각이 없는 재질은 머티리얼 번호 0)
	FakeShadow((u32, u32, u32), u32),
	/// 셰이더를 든 재질의 프로그램. (LitMaterial, UnlitMaterial, 프로그램 캐시 열쇠 그대로)
	Mesh(ShaderProgramKey),
}

impl PendingKey {
	//==============================================================================
	/// 프로그램 캐시 열쇠. (칸의 열쇠는 패스 묶음, 모서리 어둠 칸도 패스 묶음에 모서리 어둠, 기능 갈래 몸은 몸 패스와 두 낱말, 알파 시험과 디졸브는 그림자 깊이 패스, 바깥선 갈래는 바깥선 패스와 바깥선 낱말)
	//==============================================================================
	fn to_program_key(self, shader_id: u32) -> ShaderProgramKey {
		if let PendingKey::Mesh(program_key) = self {
			return program_key;
		}
		let (material_id, instance_layout_id, program_slot) = match self {
			PendingKey::Set(key) | PendingKey::AmbientOcclusion(key) | PendingKey::DepthVariant(key, _) | PendingKey::OutlineVariant(key, _) | PendingKey::FakeShadow(key, _) => key,
			PendingKey::Variant(key) => (key.0, key.1, key.3 & TOON_PROGRAM_SLOT_BITS),
			PendingKey::Mesh(program_key) => (program_key.material_id, program_key.instance_layout_id, 0),
		};
		let mut program_key = ShaderProgramKey { material_id, instance_layout_id, shader_id, pass: None, is_ambient_occlusion: false, is_morphed: program_slot & TOON_DRAW_FEATURE_MORPH != 0, is_lod_faded: program_slot & TOON_DRAW_FEATURE_LOD_FADE != 0, is_alpha_tested: false, material_keyword_mask: None, scene_keyword_mask: 0, indirect_mode: crate::graphics3d::shader::IndirectMode::Hemisphere };
		match self {
			PendingKey::Set(_) | PendingKey::Mesh(_) => {}
			PendingKey::AmbientOcclusion(_) => {
				program_key.is_ambient_occlusion = true;
			}
			PendingKey::DepthVariant(_, depth_variant) | PendingKey::FakeShadow(_, depth_variant) => {
				program_key.pass = Some(if matches!(self, PendingKey::FakeShadow(..)) { read_fake_shadow_pass(depth_variant) } else { ShaderPass::ShadowCaster });
				program_key.is_alpha_tested = depth_variant & DEPTH_VARIANT_ALPHA_TEST != 0;
				program_key.material_keyword_mask = read_depth_variant_keyword_mask(depth_variant);
			}
			PendingKey::OutlineVariant(_, outline_feature_mask) => {
				program_key.pass = Some(ShaderPass::Outline);
				program_key.material_keyword_mask = Some(outline_feature_mask);
			}
			PendingKey::Variant(key) => {
				program_key.pass = Some(ShaderPass::Forward);
				program_key.is_ambient_occlusion = key.2;
				program_key.material_keyword_mask = Some(key.3);
				program_key.scene_keyword_mask = key.4;
			}
		}
		program_key
	}

	//==============================================================================
	/// 프로그램 캐시 열쇠에서 되돌리기. (to_program_key 의 거꾸로)
	//==============================================================================
	fn from_program_key(program_key: &ShaderProgramKey) -> PendingKey {
		if program_key.shader_id != read_toon_shader().get_id() {
			return PendingKey::Mesh(*program_key);
		}
		let set_key = (program_key.material_id, program_key.instance_layout_id, read_program_slot(program_key.is_morphed, program_key.is_lod_faded));
		match (program_key.pass, program_key.material_keyword_mask) {
			(Some(ShaderPass::ShadowCaster), material_keyword_mask) => {
				PendingKey::DepthVariant(set_key, (if program_key.is_alpha_tested { DEPTH_VARIANT_ALPHA_TEST } else { 0 }) | read_keyword_mask_depth_variant(material_keyword_mask))
			}
			(Some(pass @ (ShaderPass::FakeShadow | ShaderPass::HairShadow)), material_keyword_mask) => {
				PendingKey::FakeShadow(set_key, (if pass == ShaderPass::HairShadow { FAKE_SHADOW_VARIANT_HAIR } else { 0 }) | (if program_key.is_alpha_tested { DEPTH_VARIANT_ALPHA_TEST } else { 0 }) | read_keyword_mask_depth_variant(material_keyword_mask))
			}
			(Some(ShaderPass::Outline), Some(outline_feature_mask)) => {
				PendingKey::OutlineVariant(set_key, outline_feature_mask)
			}
			(Some(_), Some(material_keyword_mask)) => {
				PendingKey::Variant((program_key.material_id, program_key.instance_layout_id, program_key.is_ambient_occlusion, material_keyword_mask, program_key.scene_keyword_mask))
			}
			_ if program_key.is_ambient_occlusion => {
				PendingKey::AmbientOcclusion(set_key)
			}
			_ => {
				PendingKey::Set(set_key)
			}
		}
	}
}

//==============================================================================
/// 그리기 줄이 그릴 때 쓸 프로그램 변형 하나. (ToonDrawQueue::read_program_requests 의 결과, 원본 { material, instanceLayout, featureMask, lightFeatureMask, isBodyDrawn, isMorphed })
//==============================================================================
pub(crate) struct ToonProgramRequest<'a> {
	pub(crate) material: Option<&'a ToonMaterial>,
	/// 담은 것이 쓰는 인스턴스 꼴. (그리기 줄이 인스턴스 버퍼를 담는 길이 생기면 그 꼴, 지금은 늘 None)
	pub(crate) instance_layout: Option<&'a ToonInstanceLayout>,
	/// 몸 기능 비트의 그리기 낱말. (몸을 그리지 않으면 None, 모프 칸이면 모프 비트가 든다)
	pub(crate) feature_mask: Option<u32>,
	/// 몸 기능 비트의 빛 낱말. (몸을 그리지 않으면 0, 원본 lightFeatureMask)
	pub(crate) light_feature_mask: u32,
	/// 모프 타깃을 넣은 프로그램 칸인지. (몸을 그리지 않는 것도 모프 칸의 바깥선과 그림자 깊이를 짓게 가른다, 원본 isMorphed)
	pub(crate) is_morphed: bool,
	/// LOD 교차 페이드 디더를 넣은 프로그램 칸인지. (꼴의 lod_fade 가 1 보다 작은 그리기, 원본 isLodFaded)
	pub(crate) is_lod_faded: bool,
	/// alpha_cutoff 를 준 그림자 드리우개라 알파 시험 그림자 깊이를 쓰는지. (원본 isShadowAlphaTested, 그림자 그리기가 고르는 것과 같은 조건)
	pub(crate) is_shadow_alpha_tested: bool,
	/// 디졸브 그림자 깊이를 쓰는 드리우개인지. (원본 isShadowDissolved)
	pub(crate) is_shadow_dissolved: bool,
	/// 바깥선 낱말. (0 이면 기본 바깥선이나 바깥선 없음, 원본 outlineFeatureMask)
	pub(crate) outline_feature_mask: u32,
}

impl ToonProgramRequest<'_> {
	//==============================================================================
	/// 그림자 깊이 칸 번호. (원본 readRequestDepthVariant, DEPTH_VARIANT_ALPHA_TEST, DEPTH_VARIANT_DISSOLVE, DEPTH_VARIANT_UV_MOTION 의 합, 0 이면 기본 깊이, 텍스처 좌표의 움직임은 몸의 그리기 낱말에서 읽는다)
	//==============================================================================
	fn read_depth_variant(&self) -> u32 {
		let is_uv_moved = self.is_shadow_alpha_tested && self.feature_mask.is_some_and(|feature_mask| feature_mask & TOON_DRAW_FEATURE_UV_MOTION != 0);
		(if self.is_shadow_alpha_tested { DEPTH_VARIANT_ALPHA_TEST } else { 0 }) | (if self.is_shadow_dissolved { DEPTH_VARIANT_DISSOLVE } else { 0 }) | (if is_uv_moved { DEPTH_VARIANT_UV_MOTION } else { 0 })
	}
}

//==============================================================================
/// 그리기 줄이 쓸 가짜 그림자나 앞머리 그림자 프로그램 하나. (원본 fakeShadowRequestList 의 { material, instanceLayout, isMorphed, isLodFaded, shadowVariant, pass })
//==============================================================================
#[derive(Clone, Copy)]
pub(crate) struct FakeShadowProgramRequest<'a> {
	/// 재질. (정점 조각만 쓴다)
	pub(crate) material_base: Option<&'a MaterialBase>,
	/// 셰이더를 든 재질. (알파 시험을 할 때만, 그 셰이더의 그림자 깊이에서 짓고 바탕색과 오파시티 텍스처를 읽는다)
	pub(crate) mesh_material: Option<&'a dyn MeshMaterial>,
	/// 모형 파일의 꼭짓점 색을 가진 모형인지. (셰이더를 든 재질의 알파 시험이 그 알파도 읽는다)
	pub(crate) has_vertex_color: bool,
	pub(crate) instance_layout: Option<&'a ToonInstanceLayout>,
	/// 칸 비트. (모프와 LOD 교차 페이드)
	pub(crate) program_slot: u32,
	/// 갈래. (read_fake_shadow_variant 와 FAKE_SHADOW_VARIANT_HAIR)
	pub(crate) shadow_variant: u32,
}

impl<'a> FakeShadowProgramRequest<'a> {
	//==============================================================================
	/// 그리기 꼴에서 짓기.
	//==============================================================================
	fn new(options: &ToonDrawOptions<'a>, mesh: &ToonMesh, instance_layout: Option<&'a ToonInstanceLayout>, program_slot: u32, shadow_variant: u32) -> FakeShadowProgramRequest<'a> {
		FakeShadowProgramRequest { material_base: read_draw_material_base(options), mesh_material: options.mesh_material.filter(|_| shadow_variant & DEPTH_VARIANT_ALPHA_TEST != 0), has_vertex_color: mesh.has_vertex_color, instance_layout, program_slot, shadow_variant }
	}

	//==============================================================================
	/// 담은 것 하나의 가짜 그림자나 앞머리 그림자 프로그램들 담기. (모프 타깃이 있으면 넣은 것과 뺀 것, 디졸브도 켤 수 있으면 둘 다, 원본 readProgramRequests 의 addFakeShadowRequests, hair_variant 는 0 이나 FAKE_SHADOW_VARIANT_HAIR)
	//==============================================================================
	pub(crate) fn collect(options: &ToonDrawOptions<'a>, mesh: &ToonMesh, instance_layout: Option<&'a ToonInstanceLayout>, is_dissolve_paired: bool, hair_variant: u32, request_list: &mut Vec<FakeShadowProgramRequest<'a>>) {
		let shadow_variant = read_fake_shadow_variant(options) & !DEPTH_VARIANT_DISSOLVE | hair_variant;
		let is_dissolve_given = (is_dissolve_paired && is_dissolvable_material(options.mesh_material)) || ToonDissolve::from_draw_options(options).read_mode_index() != 0;
		let is_lod_faded = read_lod_fade(options.lod_fade) < 1.0;
		for is_morphed in [false, true] {
			for dissolve_variant in [0, DEPTH_VARIANT_DISSOLVE] {
				if (is_morphed && mesh.get_morph().is_none()) || (dissolve_variant != 0 && !is_dissolve_given) {
					continue;
				}
				request_list.push(FakeShadowProgramRequest::new(options, mesh, instance_layout, read_program_slot(is_morphed, is_lod_faded), shadow_variant | dissolve_variant));
			}
		}
	}
}

//==============================================================================
/// 가짜 그림자 그리기가 쓰는 프로그램의 자리. (ToonRenderer::ensure_fake_shadow 의 결과)
//==============================================================================
#[derive(Clone, Copy)]
enum FakeShadowProgramKey {
	/// 툰 셰이더에서 지은 것. (fake_shadow_table 의 열쇠)
	Toon((u32, u32, u32, u32)),
	/// 셰이더를 든 재질의 알파 시험. (mesh_program_table 의 열쇠)
	Mesh(ShaderProgramKey),
}

//==============================================================================
/// 그리기 줄이 쓸 프로그램 변형 목록. (같은 변형은 한 번만)
//==============================================================================
pub(crate) struct ToonProgramRequests<'a> {
	/// 줄이 모서리 어둠을 켠 것.
	pub(crate) is_ambient_occlusion: bool,
	/// 거기에 색이나 다중 반사를 건 것. (원본 isAmbientOcclusionColored)
	pub(crate) is_ambient_occlusion_colored: bool,
	pub(crate) request_list: Vec<ToonProgramRequest<'a>>,
	/// 셰이더를 든 재질이 쓸 프로그램. (툰 몸 갈래와 상관없다)
	pub(crate) mesh_request_list: Vec<MeshProgramRequest<'a>>,
	/// 선의 판 주인이 지을 모프, 디졸브 선의 판 (is_morphed, is_dissolved) 의 목록. (원본 lineProgramList)
	pub(crate) line_program_list: Vec<usize>,
	/// 가짜 그림자와 앞머리 그림자 프로그램. (같은 것이 여럿일 수 있다, 짓기를 맡길 때 거른다)
	pub(crate) fake_shadow_request_list: Vec<FakeShadowProgramRequest<'a>>,
}

//==============================================================================
/// 미리 짓기에 더할 조합 목록. (원본 prewarmDrawQueue 의 options, 기본값은 아무것도 더하지 않음)
///
/// # 예제
/// ```rust
/// use vanilla::ToonProgramPrewarmOptions;
///
/// let options = ToonProgramPrewarmOptions::default();
/// assert!(options.light_feature_list.is_empty() && !options.lod_fade);
/// ```
//==============================================================================
#[derive(Clone, Copy, Default)]
pub struct ToonProgramPrewarmOptions<'a, 'q> {
	/// 더 읽을 그리기 줄. (나중에 나올 재질이나 인스턴스 꼴을 담은 줄, 원본 queueList)
	pub queue_list: &'a [&'a ToonDrawQueue<'q>],
	/// 그리기 줄의 모든 그리기에 더 맞춰 볼 빛 묶음. (지금 값의 기능 비트를 쓴다, 원본 lightSetList)
	pub light_set_list: &'a [&'a ToonLightSet],
	/// 더 맞춰 볼 빛 묶음 쪽 기능 조합. (조합마다 "rampTexture", "shadeStops", "rim", "shadeRim", "intensityLimit", "pointSpot", "pointDecay", "pointRange", "pointLights", "specular", "rampRows", "specularRamp", "rimShade", "backlight", "environmentDiffuse", "lightProbeDiffuse", "lightmapDiffuse", "lightmapDirection", "ambientOcclusionColor" 중 더 켜질 것의 이름, rampRows 는 여러 줄 램프 텍스처, specularRamp 는 반사 램프, rimShade 는 림 그늘, backlight 는 역광, ambientOcclusionColor 는 모서리 어둠의 색을 건 프레임, pointSpot, pointDecay, pointRange 는 점광 가운데 스포트라이트, 거리 감쇠, 반지름을 쓰는 빛이 생길 때, specular 는 하이라이트 세기를 0 보다 크게 할 때, 점광이 나타나거나 사라질 때의 짝(pointLights)은 주지 않아도 늘 짓는다, 원본 lightFeatureList)
	pub light_feature_list: &'a [&'a [&'a str]],
	/// 해 그림자를 받는 그리기에 더 맞춰 볼 거르기. (품질 단계를 바꿀 때 쓸 거르기의 변형을 미리 짓는다, 지금 거르기는 주지 않아도 짓는다, 원본 shadowFilterList)
	pub shadow_filter_list: &'a [ShadowFilter],
	/// LOD 교차 페이드 디더로 그릴 변형도 지을지. (기본 false, LodGroup 의 교차 페이드로 장면 중간에 lod_fade 를 줄 그리기가 있을 때, 담은 것마다 디더 칸의 몸, 바깥선, 그림자 깊이를 더 짓는다, 원본 lodFade)
	pub lod_fade: bool,
	/// 디졸브로 그릴 변형도 지을지. (기본 false, 장면 중간에 dissolve_mode 를 줄 그리기가 있을 때, 담은 것마다 디졸브를 넣은 몸, 바깥선, 그림자 깊이와 선의 판을 더 짓는다, dissolve_mode 를 이미 준 그리기는 진행이 0 이어도 주지 않아도 짓는다, 원본 dissolve)
	pub dissolve: bool,
	/// 캐릭터 칸이 있는 그림자 판을 받는 변형도 지을지. (기본 false, 장면 중간에 그 칸을 켜거나 품질 단계를 바꿔 칸이 생길 때, 칸이 있는 판을 이미 건 뒤의 미리 짓기와 receives_character_shadow 를 준 그리기는 주지 않아도 짓는다, 툰 그리기만, 원본 characterShadow)
	pub character_shadow: bool,
}

//==============================================================================
/// 프로그램 변형 미리 짓기의 진행. (ToonRenderer::prewarm_draw_queue 의 결과, 원본 ToonProgramPrewarm)
/// - 병렬 컴파일 확장이 없으면 만들어질 때 이미 끝나 있다. 있으면 맡긴 컴파일을 step 으로 프레임마다 나눠 끝낸다.
///
/// # 예제
/// 불러오는 동안 프레임마다 한 걸음씩 끝내고 끝나면 시작하기
/// ```rust,no_run
/// use vanilla::{ToonDrawQueue, ToonRenderer};
///
/// fn update_loading(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, queue: &ToonDrawQueue) -> bool {
/// 	let mut prewarm = renderer.prewarm_draw_queue(gl, queue);
/// 	while !prewarm.step(gl, renderer) {
/// 		// Call again each frame.
/// 	}
/// 	prewarm.is_ready()
/// }
/// ```
//==============================================================================
pub struct ToonProgramPrewarm {
	prewarm: ShaderProgramPrewarm,
}

impl ToonProgramPrewarm {
	//==============================================================================
	/// 한 걸음. (끝난 컴파일을 끝내 프로그램 칸에 넣는다, 한 걸음에 몇 개까지만, 프레임마다 부른다)
	///
	/// # 인자
	/// - `gl`: 렌더러를 지은 GL 컨텍스트.
	/// - `renderer`: prewarm_draw_queue 를 부른 렌더러.
	///
	/// # 돌려줌
	/// 모두 끝났으면 true.
	//==============================================================================
	pub fn step(&mut self, gl: &crate::GlContext, renderer: &mut ToonRenderer) -> bool {
		self.prewarm.step(gl, renderer)
	}

	//==============================================================================
	/// 다 지었는지. (그려도 되지만 안 지은 것은 그 자리에서 짓는다)
	///
	/// # 돌려줌
	/// 모두 지었으면 true.
	//==============================================================================
	pub fn is_ready(&self) -> bool {
		self.prewarm.is_ready()
	}

	//==============================================================================
	/// 다 지을 때까지 기다리기. (남은 컴파일을 이 호출 안에서 모두 끝낸다)
	///
	/// # 인자
	/// - `gl`: 렌더러를 지은 GL 컨텍스트.
	/// - `renderer`: prewarm_draw_queue 를 부른 렌더러.
	//==============================================================================
	pub fn wait(&mut self, gl: &crate::GlContext, renderer: &mut ToonRenderer) {
		self.prewarm.wait(gl, renderer);
	}

	//==============================================================================
	/// 맡긴 칸 수. (원본 getTotalCount, 병렬 컴파일 확장이 없어 그 자리에서 지은 것은 들지 않는다)
	///
	/// # 돌려줌
	/// 맡긴 칸 수.
	//==============================================================================
	pub fn get_total_count(&self) -> usize {
		self.prewarm.get_total_count()
	}

	//==============================================================================
	/// 끝낸 칸 수. (원본 getFinishedCount)
	///
	/// # 돌려줌
	/// 끝낸 칸 수.
	//==============================================================================
	pub fn get_finished_count(&self) -> usize {
		self.prewarm.get_finished_count()
	}

	//==============================================================================
	/// 진행률. (원본 getProgress, 0 ~ 1)
	///
	/// # 돌려줌
	/// 진행률. (0 ~ 1)
	//==============================================================================
	pub fn get_progress(&self) -> f64 {
		self.prewarm.get_progress()
	}
}

impl From<ToonProgramPrewarm> for ShaderProgramPrewarm {
	//==============================================================================
	/// 공통 진행으로 바꾸기. (ShaderProgramPrewarmGroup::add 에 넣을 때, 걷는 쪽은 그 렌더러)
	//==============================================================================
	fn from(toon_prewarm: ToonProgramPrewarm) -> ShaderProgramPrewarm {
		toon_prewarm.prewarm
	}
}

impl ShaderProgramPrewarmSource for ToonRenderer {
	//==============================================================================
	/// 미리 짓기 한 걸음. (원본 advancePrewarm, 맡긴 칸의 열쇠를 툰 칸으로 풀어 끝낸다)
	//==============================================================================
	fn advance_prewarm(&mut self, gl: &crate::GlContext, unit_list: &mut Vec<ShaderProgramKey>, finish_budget: usize) -> bool {
		let mut pending_list: Vec<PendingKey> = unit_list.iter().map(PendingKey::from_program_key).collect();
		let is_done = self.advance_prewarm_units(gl, &mut pending_list, finish_budget);
		*unit_list = pending_list.into_iter().map(|pending_key| self.read_pending_program_key(pending_key)).collect();
		is_done
	}
}

//==============================================================================
/// 머티리얼과 인스턴스 꼴 하나의 세 프로그램.
//==============================================================================
struct ToonProgramSet {
	/// 모든 갈래를 켠 몸. (머티리얼 텍스처와 모든 갈래의 내장 샘플러를 더해 샘플러 한도를 넘으면 None 이고, 그리기마다 켠 갈래만 지은 몸으로 그린다, 원본 solid 가 null)
	solid: Option<ToonProgramEntry>,
	outline: ToonProgramEntry,
	depth: ToonProgramEntry,
}

//==============================================================================
/// 모서리 어둠 몸 칸. (원본 readProgramSetVariant 의 "/ao" 칸, 바깥선과 그림자 깊이는 기본 칸 것을 같이 쓴다)
//==============================================================================
struct ToonAmbientOcclusionSet {
	/// 모든 갈래를 켠 모서리 어둠 몸. (머티리얼 텍스처와 모든 갈래의 내장 샘플러에 모서리 어둠 샘플러를 더해 한도를 넘으면 None 이고, 그리기마다 켠 갈래만 지은 몸으로 그린다)
	solid: Option<ToonProgramEntry>,
}

//==============================================================================
/// 툰 렌더러. (머리말 참고)
///
/// # 예제
/// 해와 바깥선 색을 정해 그린 뒤 통계를 읽고 치우기
/// ```rust,no_run
/// use vanilla::{create_capsule_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, Vector3};
///
/// fn draw_once(gl: &vanilla::GlContext) -> Result<(), String> {
/// 	let mut renderer = ToonRenderer::new(gl)?;
/// 	renderer.set_light([-0.4, -1.0, -0.3], [1.0, 0.96, 0.9], [0.45, 0.5, 0.6], [0.25, 0.22, 0.2]);
/// 	renderer.set_outline_color([0.1, 0.06, 0.08, 1.0]);
/// 	let mut builder = MeshBuilder::new();
/// 	builder.add_part(&create_capsule_geometry(0.3, 0.6, 8, 16), &Matrix4::create_identity(), "#a0d0a0", ToonPartOptions { outline_width: 0.02, ..ToonPartOptions::default() });
/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("empty mesh")?;
/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
/// 	let projection_matrix = Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0);
/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &projection_matrix);
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(0.0, 0.0, 50.0), ToonDrawOptions::default());
/// 	renderer.end_frame(gl);
/// 	let statistics = renderer.get_frame_statistics();
/// 	assert_eq!((statistics.drawn_object_count, statistics.culled_object_count), (1, 1));
/// 	renderer.delete_mesh(gl, mesh);
/// 	renderer.destroy(gl);
/// 	Ok(())
/// }
/// ```
//==============================================================================
pub struct ToonRenderer {
	/// 3D 렌더러 바탕. (프레임 시작과 끝, GL 상태 적어 두기와 되돌리기, 화면 사각형, 카메라 상대 렌더 원점, 프레임 블록 고리, 프레임 통계, 원본은 상속, 러스트는 품고 Deref)
	renderer: Renderer3D,
	/// (머티리얼 번호, 인스턴스 꼴 번호, 칸 비트) → 세 프로그램. (원본 열쇠 "번호/번호" 와 "번호/번호/morph", "번호/번호/lodFade", 칸 비트는 TOON_PROGRAM_SLOT_BITS 가운데 켠 것, 짓지 못했으면 None, 다시 짓지 않는다)
	program_set_table: HandleTable<(u32, u32, u32), Option<ToonProgramSet>>,
	/// 그림자를 받지 않을 때 그림자 유닛에 묶는 1x1 비교 깊이 텍스처. (깊이 1 이라 늘 빛을 받음)
	empty_shadow_texture: GlTexture,
	/// 텍스처를 주지 않은 바탕색, 빛남, 데칼 유닛에 묶는 1x1 흰 텍스처.
	white_texture: GlTexture,
	light_set: ToonLightSet,
	outline_color: [f64; 4],
	is_hdr_output: bool,
	shadow_input: Option<ToonShadowInput>,
	/// 바깥선 블록(ToonDrawOutline)의 갈래. (값이 같은 블록은 하나, 재질 블록(ToonDrawMaterial)의 갈래는 Renderer3D 가 든다)
	outline_blocks: RefCell<BlockCache>,
	/// 자동 인스턴싱 묶음 자리. (색 패스와 그림자 패스가 따로 센다)
	batch_slots: RefCell<Vec<BatchSlot>>,
	shadow_batch_slots: RefCell<Vec<BatchSlot>>,
	/// 지금 그리는 묶음의 자리. (DrawBounds::BatchData 의 그리기에서만 읽는다)
	batch_slot_index: usize,
	/// 물체마다의 점광 번호 목록. (점광이 많은 장면에서만 쓴다)
	point_light_list: RefCell<PointLightList>,
	/// 다음 프레임을 시작할 때 프로그램을 지울 재질의 번호. (release_material)
	released_material_id_list: RefCell<Vec<u32>>,
	/// 번호 목록을 넣어 짓지 못한 재질 프로그램. (보통 몸으로 그린다, 원본 #unlistedProgramKeys)
	unlisted_program_keys: std::collections::HashSet<ShaderProgramKey>,
	/// 자동 인스턴싱 행렬을 담는 칸. (다시 쓴다)
	batch_data: RefCell<Vec<f32>>,
	instance_data: Vec<f32>,
	/// 스킨 모형의 드로어블을 인스턴스로 그리려 한 것을 알렸는지.
	is_instancing_reported: bool,
	/// draw_skinned_model 이 드로어블을 차례 맞추는 칸. (그리기 차례 값과 드로어블 자리, 다시 쓴다)
	skinned_draw_list: Vec<(i32, usize)>,
	/// 프로그램마다 유니폼 이름별 마지막에 올린 값. (원본 uniformSlotTable, 같은 값이면 GL 에 다시 올리지 않는다)
	uniform_slot_table: RefCell<HandleTable<GlProgram, HandleTable<String, ToonUniformSlot>>>,
	/// 유니폼 기억의 판 번호. (원본 uniformSerial, 올리면 모든 프로그램의 기억을 잊는다)
	uniform_serial: Cell<u64>,
	/// 껍데기 바깥선의 거리 배. ([기준 거리 (0 이면 끔), 가장 작은 배, 가장 큰 배])
	outline_distance_scale: [f64; 3],
	/// 껍데기 바깥선이 사라지는 거리. ([가까운 거리, 먼 거리], 먼 거리가 가까운 거리 이하면 끔)
	outline_fade_distance: [f64; 2],
	/// 받을 점광과 스포트라이트 그림자.
	local_shadow_input: Option<ToonLocalShadowInput>,
	/// 마지막으로 받은 기본 장면 빛의 그림자 판 번호. (LightEnvironment::get_shadow_version)
	received_shadow_version: u64,
	/// 해 그림자 거르기. (원본 #shadowFilter, 처음 Pcf3x3)
	shadow_filter: ShadowFilter,
	/// 해 그림자를 받는지. (품질 항목 ShadowEnabled, 꺼지면 set_shadow 로 받은 그림자를 읽지 않는다)
	is_shadow_enabled: bool,
	/// 점광과 스포트라이트 그림자를 받는지. (품질 항목 LocalShadowEnabled)
	is_local_shadow_enabled: bool,
	/// 그림자 꿰뚫음을 거는지. (품질 항목 ShadowPenetration, 꺼지면 그리기 꼴의 shadow_extinction 을 무시한다)
	is_shadow_extinction_enabled: bool,
	/// 그림자 꿰뚫음이 품질 항목 ShadowPenetration 을 따르는지.
	is_shadow_extinction_quality_following: bool,
	/// 거르기가 품질 항목 ShadowFilter 를 따르는지. (처음 따름, set_shadow_filter 를 부르면 끈다)
	is_shadow_filter_quality_following: bool,
	/// 해 그림자 받기가 품질 항목 ShadowEnabled 를 따르는지.
	is_shadow_enabled_quality_following: bool,
	/// 점광 그림자 받기가 품질 항목 LocalShadowEnabled 를 따르는지.
	is_local_shadow_enabled_quality_following: bool,
	/// 덜어 낼 기능 비트. (품질 항목 ToonFeatureMask 꼴, 그리기 낱말 비트 x 4194304 + 빛 낱말 비트, 0 이면 덜지 않음)
	feature_quality_mask: u64,
	/// 덜어 낼 그리기 낱말. (read_quality_feature_masks)
	quality_draw_feature_mask: u32,
	/// 덜어 낼 빛 낱말. (read_quality_feature_masks)
	quality_light_feature_mask: u32,
	/// 환경광 블록과 반사 큐브맵의 묶음. (원본 #environmentBlockBuffer)
	environment_block_buffer: EnvironmentBlockBuffer,
	/// 지금 프로브 유닛에 묶은 배열 텍스처. (None 이면 모름)
	bound_reflection_probe_texture: Cell<Option<GlTexture>>,
	/// 프로브를 찍는 프레임이 끝나면 되돌릴 값. (HDR 출력, 모서리 어둠, 화면 사각형)
	capture_state: Option<ProbeCaptureState>,
	/// 막힌 프로브를 가리려고 뒷면만 그리는 프레임인지.
	is_backface_capture: bool,
	/// 배경 하늘 그리기. (처음 그릴 때 짓는다, 원본 #skyRenderer)
	sky_renderer: RefCell<Option<SkyRenderer>>,
	/// 덜 기능이 품질 항목 ToonFeatureMask 를 따르는지.
	is_feature_mask_quality_following: bool,
	/// 마지막으로 건 품질 설정의 바뀜 차례 번호. (None 이면 다음에 건다)
	applied_quality_change_serial: Option<u64>,
	/// PCSS 가 해 그림자 유닛을 날 깊이로 읽을 때 묶는 샘플러 객체. (처음 쓸 때 짓는다, 그리기가 &self 로 지어 Cell)
	shadow_depth_sampler: Cell<Option<glow::Sampler>>,
	/// 모서리 어둠. (원본 #ambientOcclusionInput, None 이면 기본 몸 프로그램)
	ambient_occlusion_input: Option<ToonAmbientOcclusionInput>,
	/// 모서리 어둠의 색. (원본 #ambientOcclusionColor, 선형, 기본 검정, 텍스처를 풀면 처음 값)
	ambient_occlusion_color: [f64; 3],
	/// 셰이더를 든 재질의 몸이 화면 공간 반사가 바꿀 몫을 알파에 적는지. (원본 #isReflectionShareWritten, 그리기 줄이 반사하는 불투명한 그리기마다 켜고 끈다)
	is_reflection_share_written: bool,
	/// 셰이더를 든 재질의 몸을 그리는 패스. (원본 #meshBodyPass, 그리기 줄이 표면 아래 흐림의 판에 그리는 동안만 Subsurface)
	mesh_body_pass: ShaderPass,
	/// 모서리 어둠이 바탕색으로 물드는지. (원본 #isAmbientOcclusionMultiBounce, 다중 반사)
	is_ambient_occlusion_multi_bounce: bool,
	/// (머티리얼 번호, 인스턴스 꼴 번호, 칸 비트) → 모서리 어둠 몸 칸. (원본 열쇠 "번호/번호/ao" 의 칸, 바깥선과 그림자 깊이는 기본 칸 것을 같이 쓴다, 짓지 못했으면 None 이라 기본 칸으로 그린다)
	ambient_occlusion_program_table: HandleTable<(u32, u32, u32), Option<ToonAmbientOcclusionSet>>,
	/// (머티리얼 번호, 인스턴스 꼴 번호, 모서리 어둠인지, 그리기 낱말, 빛 낱말) → 쓰는 기능 갈래만 남긴 몸 프로그램. (원본 programSet.variants, 짓지 못했으면 None 이고 기본 몸 칸으로 그린다)
	solid_variant_table: HandleTable<(u32, u32, bool, u32, u32), Option<ToonProgramEntry>>,
	/// (머티리얼 번호, 인스턴스 꼴 번호, 칸 비트, 그림자 깊이 칸 번호) → 알파 시험이나 디졸브 그림자 깊이 칸. (원본 programSet.depthVariants, 처음 쓸 때 짓고, 짓지 못했으면 None 이라 갈래 없는 그림자 깊이 칸으로 그린다, 모서리 어둠 칸과 상관없이 기본 칸의 것)
	depth_variant_table: HandleTable<(u32, u32, u32, u32), Option<ToonProgramEntry>>,
	/// (머티리얼 번호, 인스턴스 꼴 번호, 칸 비트, 바깥선 낱말) → 켠 바깥선 갈래만 넣은 바깥선 칸. (원본 programSet.outlineVariants, 처음 쓸 때 짓고, 짓지 못했으면 None 이라 기본 바깥선 칸으로 그린다, 모서리 어둠 칸과 상관없이 기본 칸의 것)
	outline_variant_table: HandleTable<(u32, u32, u32, u32), Option<ToonProgramEntry>>,
	/// (머티리얼 번호, 인스턴스 꼴 번호, 칸 비트, 갈래) → 가짜 그림자 칸. (원본 #fakeShadowPrograms, 처음 쓸 때 짓고, 짓지 못했으면 None 이라 그리지 않는다, 정점 조각이 없는 재질은 머티리얼 번호 0)
	fake_shadow_table: HandleTable<(u32, u32, u32, u32), Option<ToonProgramEntry>>,
	/// 앞머리 그림자를 그리는 걸음. (원본 #hairShadowDraw, begin_hair_shadow_draws 의 인자, 아니면 None)
	hair_shadow_draw: Option<HairShadowDraw>,
	/// 머리카락 깊이 판. (원본 #hairShadowTarget, 화면 공간 앞머리 그림자를 처음 그릴 때 짓는다)
	hair_shadow_target: RefCell<HairShadowTarget>,
	/// 툰 셰이더(vanilla/toon) 프로그램의 맡긴 짓기, 비동기 짓기, 샘플러 한도 알림. (원본 #programCache, 맡긴 짓기는 칸의 열쇠 → 프로그램, 그릴 때 꺼내 끝내 쓴다)
	/// 셰이더를 든 재질의 프로그램. (열쇠 → 프로그램 칸, 짓지 못했으면 None)
	mesh_program_table: HandleTable<ShaderProgramKey, Option<MeshProgramEntry>>,
	/// 셰이더 번호 → 키워드 비트와 샘플러 유닛 표.
	mesh_shader_table: RefCell<HandleTable<u32, Rc<MeshShaderTable>>>,
	program_cache: ShaderProgramCache,
	/// 툰 셰이더. (원본 TOON_SHADER, 프로그램 캐시 열쇠의 셰이더 자리)
	shader: Rc<Shader>,
	/// 빛 낱말을 셈한 빛 묶음 번호와 판 번호와 빛 낱말. (원본 #featureLightSet, #featureLightVersion, #featureLightMask)
	feature_light_cache: Cell<(u32, u64, u32)>,
	/// 다음 draw_with_count 가 물체별 빛 목록에 쓸 경계. (원본 #drawBoundsKind, 부르는 쪽이 정하고 draw_with_count 가 읽자마자 모름으로 되돌린다)
	draw_bounds: DrawBounds,
	/// 다음 draw_with_count 의 재질 블록. (그리기 줄이 정렬하며 이미 찾은 것, 자리와 번호, 부르는 쪽이 정하고 draw_with_count 가 읽자마자 비운다)
	known_material_block: Option<(usize, u64)>,
	/// 앞서 센 내장 샘플러 수. (두 낱말과 수)
	builtin_sampler_memo: (u32, u32, usize),
	/// 영구 인스턴스 버퍼 그리기의 월드 옮김. (draw_mesh_instance_buffer 가 정하고 draw_with_count 가 읽는다, None 이면 없음)
	instance_buffer_shift: Option<[f64; 3]>,
	/// 영구 인스턴스 버퍼 그리기의 world_offset. (렌더 원점을 빼지 않은 것)
	instance_buffer_offset: [f64; 3],
	/// instanceOrigin 유니폼에 0 아닌 값을 쓴 적이 있는지. (쓴 뒤로는 다른 인스턴스 그리기에서 0 으로 되돌린다)
	is_instance_origin_written: Cell<bool>,
	/// 판이 없을 때 받을 해 그림자. (원본 #textureShadowInput, 깊이 텍스처와 행렬로 받은 것이나 빈 것, SkinnedModelRenderer 가 품은 렌더러만)
	texture_shadow_input: Option<ToonShadowInput>,
	/// 부르는 쪽의 상태로 그리는 패스의 값. (원본 #directPass, begin_direct_pass, 아니면 None)
	direct_pass: Option<DirectPass3D>,
	/// 부르는 쪽의 상태로 그리는 패스가 끝에 유닛 0 에 되돌릴 텍스처. (원본 #directFirstTexture, 점광 그림자를 받거나 툰 재질을 그려 유닛 0 에 깊이를 묶는 패스만, 아니면 None)
	direct_first_texture: Option<Option<GlTexture>>,
}

//==============================================================================
/// 툰 렌더러를 Renderer3D 로 보기. (원본 상속, 프레임 체계 함수를 그대로 부른다)
//==============================================================================
impl std::ops::Deref for ToonRenderer {
	type Target = Renderer3D;

	//==============================================================================
	/// 바탕 렌더러.
	//==============================================================================
	fn deref(&self) -> &Renderer3D {
		&self.renderer
	}
}

//==============================================================================
/// 툰 렌더러를 고칠 수 있는 Renderer3D 로 보기. (set_screen_rect, set_camera_relative_rendering, set_shadow_atlas_tile 같은 바탕 함수)
//==============================================================================
impl std::ops::DerefMut for ToonRenderer {
	//==============================================================================
	/// 고칠 수 있는 바탕 렌더러.
	//==============================================================================
	fn deref_mut(&mut self) -> &mut Renderer3D {
		&mut self.renderer
	}
}

//==============================================================================
/// 모서리 어둠 입력. (원본 { texture, origin, directLightingStrength })
//==============================================================================
struct ToonAmbientOcclusionInput {
	texture: GlTexture,
	/// 이번 프레임 뷰포트의 왼쪽 아래. (begin_frame 이 적는다)
	origin: [f64; 2],
	/// 직접 빛에 미치는 몫. (0 ~ 1)
	direct_lighting_strength: f64,
}

//==============================================================================
/// 툰 렌더러를 지을 때의 꼴. (원본 생성 options)
///
/// # 예제
/// 선형 색 공간 렌더러 짓기
/// ```rust,no_run
/// use vanilla::{ColorSpace, ToonRenderer, ToonRendererOptions};
///
/// fn create_linear_renderer(gl: &vanilla::GlContext) -> Result<ToonRenderer, String> {
/// 	let renderer = ToonRenderer::new_with_options(gl, ToonRendererOptions { color_space: ColorSpace::Linear })?;
/// 	assert_eq!(renderer.get_color_space(), ColorSpace::Linear);
/// 	Ok(renderer)
/// }
/// ```
//==============================================================================
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToonRendererOptions {
	/// 색 공간. (원본 colorSpace, 기본은 엔진의 색 공간 EngineConfiguration::color_space, 엔진이 없으면 Gamma)
	pub color_space: ColorSpace,
}

impl Default for ToonRendererOptions {
	//==============================================================================
	/// 기본값. (색 공간은 엔진의 것)
	//==============================================================================
	fn default() -> Self {
		ToonRendererOptions { color_space: read_engine_color_space() }
	}
}

//==============================================================================
/// 받을 그림자의 캐릭터 칸 값. (칸이 없는 판이면 None, 원본 applyShadowInput 의 characterInput)
//==============================================================================
fn read_character_shadow_input(target: &ShadowTarget, light_view_projection_matrix: &Matrix4, depth_bias: f64, normal_bias: f64, shadow_filter: ShadowFilter, light_angular_radius: f64) -> Option<ToonCharacterShadowInput> {
	let resolution = target.character_resolution;
	if resolution <= 0 {
		return None;
	}
	Some(ToonCharacterShadowInput {
		resolution,
		bias: read_shadow_bias(light_view_projection_matrix, resolution, depth_bias, normal_bias, read_shadow_filter_radius(shadow_filter)),
		filter_settings: read_shadow_filter_settings(light_view_projection_matrix, resolution, shadow_filter, light_angular_radius),
		regions: target.read_shadow_regions(),
	})
}

//==============================================================================
/// 껍데기 바깥선에 곱할 해의 색 읽기. (유니티 툰 셰이더 바깥선과 같이 세기가 1 이상이면 세기로 나눈다, 세기는 0.299 R + 0.587 G + 0.114 B)
//==============================================================================
fn read_outline_light_color(sun_color: [f64; 3]) -> [f64; 3] {
	let intensity = 0.299 * sun_color[0] + 0.587 * sun_color[1] + 0.114 * sun_color[2];
	if intensity < 1.0 {
		sun_color
	}
	else {
		[sun_color[0] / intensity, sun_color[1] / intensity, sun_color[2] / intensity]
	}
}

//==============================================================================
/// 빛 색 쓰기 몫을 섞은 바깥선 빛 색. (원본 readOutlineLightColorWithUsage, 몸 셰이더의 mix(vec3(1.0), 빛 색, 몫) 과 같은 셈)
/// - 몫이 1 이면 read_outline_light_color 그대로, 0 이면 흰색이다.
//==============================================================================
fn read_outline_light_color_with_usage(sun_color: [f64; 3], usage_amount: f64) -> [f64; 3] {
	if usage_amount <= 0.0 {
		return [1.0; 3];
	}
	let light_color = read_outline_light_color(sun_color);
	if usage_amount >= 1.0 {
		return light_color;
	}
	[1.0 - usage_amount + light_color[0] * usage_amount, 1.0 - usage_amount + light_color[1] * usage_amount, 1.0 - usage_amount + light_color[2] * usage_amount]
}

//==============================================================================
/// 평면에 비친 행렬 짓기. (평면 위 한 점과 노멀, 평면 거울의 모형이나 보기 행렬에 곱한다)
/// - 비친 행렬로 그리면 감기가 뒤집힌다. ToonRenderer 는 모형 행렬의 행렬식이 음수면 스스로 앞면을 뒤집는다. (is_mirrored 로 정할 수도 있다)
///
/// # 인자
/// - `plane_point`: 평면 위 한 점. ([x, y, z])
/// - `plane_normal`: 평면의 노멀. ([x, y, z], 길이는 상관없다)
///
/// # 돌려줌
/// 평면에 비친 행렬.
//==============================================================================
pub fn create_reflection_matrix(plane_point: [f64; 3], plane_normal: [f64; 3]) -> Matrix4 {
	let length = (plane_normal[0] * plane_normal[0] + plane_normal[1] * plane_normal[1] + plane_normal[2] * plane_normal[2]).sqrt();
	let (normal_x, normal_y, normal_z) = if length > 0.0 { (plane_normal[0] / length, plane_normal[1] / length, plane_normal[2] / length) } else { (0.0, 1.0, 0.0) };
	let distance = normal_x * plane_point[0] + normal_y * plane_point[1] + normal_z * plane_point[2];
	let mut matrix = Matrix4::create_identity();
	let elements = &mut matrix.elements;
	elements[0] = (1.0 - 2.0 * normal_x * normal_x) as f32;
	elements[1] = (-2.0 * normal_x * normal_y) as f32;
	elements[2] = (-2.0 * normal_x * normal_z) as f32;
	elements[4] = (-2.0 * normal_y * normal_x) as f32;
	elements[5] = (1.0 - 2.0 * normal_y * normal_y) as f32;
	elements[6] = (-2.0 * normal_y * normal_z) as f32;
	elements[8] = (-2.0 * normal_z * normal_x) as f32;
	elements[9] = (-2.0 * normal_z * normal_y) as f32;
	elements[10] = (1.0 - 2.0 * normal_z * normal_z) as f32;
	elements[12] = (2.0 * distance * normal_x) as f32;
	elements[13] = (2.0 * distance * normal_y) as f32;
	elements[14] = (2.0 * distance * normal_z) as f32;
	matrix
}

impl ToonRenderer {
	//==============================================================================
	/// 셰이더 소스. ((정점, 조각) 세 벌: 몸, 바깥선, 그림자 깊이, 기본 프로그램)
	///
	/// # 돌려줌
	/// (정점, 조각) 소스 세 벌. (몸, 바깥선, 그림자 깊이)
	//==============================================================================
	pub fn read_program_sources() -> [(String, String); 3] {
		ToonRenderer::read_material_program_sources(None, None, false, read_engine_color_space(), false)
	}

	//==============================================================================
	/// 머티리얼과 인스턴스 꼴의 셰이더 소스. ((정점, 조각) 세 벌, 어트리뷰트 자리는 compose_toon_program_sources 의 attribute_locations)
	///
	/// # 인자
	/// - `material`: 셰이더 조각을 끼울 머티리얼. (None 이면 빈 조각)
	/// - `instance_layout`: 인스턴스 꼴. (None 이면 없음)
	/// - `is_ambient_occlusion`: 모서리 어둠을 켠 프레임의 몸 프로그램인지. (원본 기본 false, set_ambient_occlusion_texture 로 텍스처를 건 프레임은 이 몸 프로그램을 쓴다)
	/// - `color_space`: 색 공간. (원본 기본은 엔진의 색 공간, 렌더러가 짓는 것과 같은 값을 준다)
	/// - `is_morphed`: 모프 타깃(TOON_MORPH_GLSL)을 넣은 프로그램인지. (원본 기본 false, 모프 가중치를 쓰는 그리기는 이 프로그램으로 그린다)
	///
	/// # 돌려줌
	/// (정점, 조각) 소스 세 벌. (몸, 바깥선, 그림자 깊이)
	//==============================================================================
	pub fn read_material_program_sources(material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, is_morphed: bool) -> [(String, String); 3] {
		let source_list = ToonRenderer::read_variant_program_sources(material, instance_layout, is_ambient_occlusion, color_space, is_morphed, None, 0, false);
		let mut source_iterator = source_list.into_iter();
		let mut next_pair = || source_iterator.next().unwrap_or_default();
		[next_pair(), next_pair(), next_pair()]
	}

	//==============================================================================
	/// 머티리얼과 인스턴스 꼴과 그리기 낱말로 렌더러가 그 그리기에 짓는 것과 같은 셰이더 소스. (원본 readProgramSources 의 featureMask, lightFeatureMask, isShadowAlphaTested 를 받는 길)
	/// - 렌더러가 링크하는 소스와 바이트까지 같아 미리 지을 때(브라우저 프로그램 캐시나 드라이버의 셰이더 캐시)에 걸린다. 낱말을 주지 않으면 read_material_program_sources 와 같다.
	///
	/// # 인자
	/// - `material`: 셰이더 조각을 끼울 머티리얼. (None 이면 빈 조각)
	/// - `instance_layout`: 인스턴스 꼴. (None 이면 없음)
	/// - `is_ambient_occlusion`: 모서리 어둠을 켠 프레임의 몸 프로그램인지.
	/// - `color_space`: 색 공간. (렌더러가 짓는 것과 같은 값을 준다)
	/// - `is_morphed`: 모프 타깃을 넣은 프로그램인지. (feature_mask 에 모프 비트가 있으면 그것도 같은 뜻이다)
	/// - `feature_mask`: 몸의 그리기 낱말. (None 이면 모든 갈래를 켠 몸, 렌더러가 그리기 꼴로 정하는 기능 비트와 같은 값을 주면 렌더러가 그 그리기에 짓는 몸과 같은 소스다)
	///   비트 i 는 baseTexture, emissiveTexture, decalTexture, matcap, angelRing, shadow, normalMap, boxProjection, maskTexture, shadeColorTexture, faceShadowTexture, hairHighlight, hairShiftTexture, alphaTest 차례이고, 1073741824 는 모프 타깃이다. (모프 비트가 있으면 is_morphed 와 같다, alphaTest 는 alpha_cutoff 를 준 그리기)
	///   16384 는 LOD 교차 페이드 디더다. (있으면 몸, 바깥선, 그림자 깊이 소스 모두 디더를 넣은 칸의 것, 꼴의 lod_fade 가 1 보다 작은 그리기)
	///   32768 은 shadeGrade, 65536 은 maximumBrightness, 131072 는 vertexShade, 262144 는 sunOverride, 524288 은 rampRowControl, 1048576 은 matcapTransform, 2097152 는 matcapNormalTexture, 4194304 는 hatching, 8388608 은 parallax, 16777216 은 emissionAnimation 이다.
	///   33554432 는 dissolve 다. (디졸브를 켠 그리기, 몸만이 아니라 바깥선과 그림자 깊이 소스에도 디졸브가 들어간다)
	///   (켤 때만 몸 소스에 셈을 더하는 갈래, 꼴의 shade_grade_strength 와 mask_texture, maximum_brightness, vertex_shade_offset_channel 이나 vertex_diffuse_channel, sun_direction_override, ramp_row_from_control 과 control_texture,
	///   matcap_texture 와 기본값이 아닌 matcap_blur, matcap_uv_scale, matcap_uv_rotation, is_matcap_roll_stabilized, is_matcap_mask_inverted, matcap_texture 와 matcap_normal_texture 를 준 그리기, hatching_texture, 0 이 아닌 parallax_scale, 빛남 흐름, 돌림, 시간 색, 시점 색을 준 그리기, 두 매트캡 갈래는 matcap 과 같이 켤 때만 들어간다)
	/// - `light_feature_mask`: 몸의 빛 낱말. (feature_mask 가 Some 일 때만 본다, 비트 i 는 rampTexture, shadeStops, rim, shadeRim, intensityLimit, pointSpot, pointDecay, pointRange, pointLights, specular, softShadow, shadowCompare, rampRows, specularRamp, rimShade, backlight 차례, pointLights 는 셰이더에 넘기는 점광이 있을 때, specular 는 하이라이트 세기가 0 보다 클 때, 4096 rampRows, 8192 specularRamp, 16384 rimShade, 32768 backlight 는 켤 때만 몸 소스에 셈을 더하는 갈래, rimShade 는 림 그늘 세기가 0 보다 크거나, backlight 는 역광 색이 있는 빛 묶음, 65536 environmentDiffuse, 131072 lightProbeDiffuse, 262144 lightmapDiffuse, 524288 lightmapDirection, 1048576 ambientOcclusionColor 도 켤 때만 들어가고, ambientOcclusionColor 는 모서리 어둠의 색을 건 프레임이며 is_ambient_occlusion 이 참일 때만 들어간다)
	/// - `is_shadow_alpha_tested`: alpha_cutoff 를 준 그리기가 그림자를 드리우는지. (true 면 넷째로 알파 시험 그림자 깊이 소스를 붙인다)
	///
	/// # 돌려줌
	/// (정점, 조각) 소스. (몸, 바깥선, 그림자 깊이, is_shadow_alpha_tested 면 알파 시험 그림자 깊이까지)
	//==============================================================================
	pub fn read_variant_program_sources(material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, is_morphed: bool, feature_mask: Option<u32>, light_feature_mask: u32, is_shadow_alpha_tested: bool) -> Vec<(String, String)> {
		// 렌더러와 같은 셈: 모든 갈래를 켠 낱말은 기본 몸이고, 아니면 꺼진 갈래를 지운 몸이다. (툰 셰이더 vanilla/toon 의 패스마다, ensure_solid_variant, start_solid_program)
		let is_morphed_program = is_morphed || feature_mask.is_some_and(|feature_mask| feature_mask & TOON_DRAW_FEATURE_MORPH != 0);
		let is_lod_faded_program = feature_mask.is_some_and(|feature_mask| feature_mask & TOON_DRAW_FEATURE_LOD_FADE != 0);
		let toon_shader = read_toon_shader();
		let request = ShaderProgramRequest { material: material.map(|material| material.get_material_base()), instance_layout, material_keyword_mask: feature_mask, scene_keyword_mask: feature_mask.map(|_| light_feature_mask), is_morphed: is_morphed_program, is_lod_faded: is_lod_faded_program, is_ambient_occlusion, color_space: Some(color_space), ..ShaderProgramRequest::default() };
		// 바깥선 패스의 재질 낱말 자리는 바깥선 낱말이라 몸의 낱말을 넘기지 않는다. (기본 바깥선이나 디졸브 바깥선, 다른 바깥선 갈래 소스는 read_outline_program_sources)
		let outline_feature_mask = feature_mask.filter(|feature_mask| feature_mask & TOON_DRAW_FEATURE_DISSOLVE != 0).map(|_| TOON_OUTLINE_FEATURE_DISSOLVE);
		let mut request_list = vec![ShaderProgramRequest { pass: Some(ShaderPass::Forward), ..request }, ShaderProgramRequest { pass: Some(ShaderPass::Outline), material_keyword_mask: outline_feature_mask, scene_keyword_mask: None, ..request }, ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), ..request }];
		if is_shadow_alpha_tested {
			request_list.push(ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), is_alpha_tested: true, ..request });
		}
		request_list.iter().map(|request| toon_shader.read_program_sources(request).map(|sources| (sources.vertex_shader, sources.fragment_shader)).unwrap_or_default()).collect()
	}

	//==============================================================================
	/// 바깥선 갈래를 넣은 바깥선 셰이더 소스. (원본 readOutlineProgramSources, 렌더러가 그 바깥선 꼴의 그리기에 짓는 것과 바이트까지 같다, 미리 지을 때 쓴다)
	///
	/// # 인자
	/// - `material`: 셰이더 조각을 끼울 머티리얼. (None 이면 빈 조각)
	/// - `instance_layout`: 인스턴스 꼴. (None 이면 없음)
	/// - `color_space`: 색 공간. (렌더러가 짓는 것과 같은 값을 준다)
	/// - `is_morphed`: 모프 타깃을 넣은 프로그램인지.
	/// - `is_lod_faded`: LOD 교차 페이드 디더를 넣은 프로그램인지.
	/// - `outline_feature_mask`: 바깥선 낱말. (1 outline_width_texture, 2 outline_color_texture, 4 0 보다 큰 outline_base_color_blend, 8 디졸브, 16 0 이 아닌 outline_vertex_depth_scale 과 껍데기 깊이 밀기가 있는 모형, 0 이면 기본 바깥선)
	///
	/// # 돌려줌
	/// (정점, 조각) 바깥선 소스.
	///
	/// # 예제
	/// 굵기 텍스처와 바탕색 섞기를 쓰는 바깥선 소스
	/// ```rust
	/// use vanilla::{ColorSpace, ToonRenderer};
	///
	/// let (vertex_source, fragment_source) = ToonRenderer::read_outline_program_sources(None, None, ColorSpace::Gamma, false, false, 1 | 4);
	/// assert!(vertex_source.contains("outlineWidthTexture"));
	/// assert!(fragment_source.contains("outlineSurfaceColor"));
	/// let (plain_vertex_source, _) = ToonRenderer::read_outline_program_sources(None, None, ColorSpace::Gamma, false, false, 0);
	/// assert_eq!(plain_vertex_source, ToonRenderer::read_material_program_sources(None, None, false, ColorSpace::Gamma, false)[1].0);
	/// ```
	//==============================================================================
	pub fn read_outline_program_sources(material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, color_space: ColorSpace, is_morphed: bool, is_lod_faded: bool, outline_feature_mask: u32) -> (String, String) {
		let request = ShaderProgramRequest { pass: Some(ShaderPass::Outline), material: material.map(|material| material.get_material_base()), instance_layout, material_keyword_mask: if outline_feature_mask != 0 { Some(outline_feature_mask) } else { None }, is_morphed, is_lod_faded, color_space: Some(color_space), ..ShaderProgramRequest::default() };
		read_toon_shader().read_program_sources(&request).map(|sources| (sources.vertex_shader, sources.fragment_shader)).unwrap_or_default()
	}

	//==============================================================================
	/// 가짜 그림자 프로그램의 소스 반환. (원본 readFakeShadowProgramSources, 렌더러가 가짜 그림자 그리기에 짓는 것과 같은 소스, ShaderWarmer 로 미리 링크해 둘 것)
	///
	/// # 인자
	/// - `material`: 머티리얼. (None 이면 빈 조각, 정점 조각만 쓴다)
	/// - `instance_layout`: 인스턴스 꼴. (None 이면 없음)
	/// - `color_space`: 색 공간. (렌더러가 짓는 것과 같은 값을 준다)
	/// - `is_morphed`: 모프 타깃을 쓰는 그리기인지.
	/// - `is_lod_faded`: LOD 교차 페이드 디더로 그리는 그리기인지.
	/// - `is_alpha_tested`: alpha_cutoff 를 준 그리기인지.
	/// - `is_dissolved`: 디졸브를 켠 그리기인지.
	///
	/// # 돌려줌
	/// (정점, 조각) 가짜 그림자 소스.
	///
	/// # 예제
	/// 가짜 그림자 소스 읽기
	/// ```rust
	/// use vanilla::{ColorSpace, ToonRenderer};
	///
	/// let (vertex_source, fragment_source) = ToonRenderer::read_fake_shadow_program_sources(None, None, ColorSpace::Gamma, false, false, false, false);
	/// assert!(vertex_source.contains("fakeShadowShift"));
	/// assert!(fragment_source.contains("fakeShadowColor"));
	/// ```
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub fn read_fake_shadow_program_sources(material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, color_space: ColorSpace, is_morphed: bool, is_lod_faded: bool, is_alpha_tested: bool, is_dissolved: bool) -> (String, String) {
		let request = ShaderProgramRequest { pass: Some(ShaderPass::FakeShadow), material: material.map(|material| material.get_material_base()), instance_layout, material_keyword_mask: if is_dissolved { Some(TOON_DRAW_FEATURE_DISSOLVE) } else { None }, is_morphed, is_lod_faded, is_alpha_tested, color_space: Some(color_space), ..ShaderProgramRequest::default() };
		read_toon_shader().read_program_sources(&request).map(|sources| (sources.vertex_shader, sources.fragment_shader)).unwrap_or_default()
	}

	//==============================================================================
	/// 화면 공간 앞머리 그림자 프로그램의 소스 반환. (원본 readHairShadowProgramSources, 렌더러가 앞머리 그림자를 받는 그리기에 짓는 것과 같은 소스, ShaderWarmer 로 미리 링크해 둘 것)
	///
	/// # 인자
	/// - `material`: 머티리얼. (None 이면 빈 조각, 정점 조각만 쓴다)
	/// - `instance_layout`: 인스턴스 꼴. (None 이면 없음)
	/// - `color_space`: 색 공간. (렌더러가 짓는 것과 같은 값을 준다)
	/// - `is_morphed`: 모프 타깃을 쓰는 그리기인지.
	/// - `is_lod_faded`: LOD 교차 페이드 디더로 그리는 그리기인지.
	/// - `is_alpha_tested`: alpha_cutoff 를 준 그리기인지.
	/// - `is_dissolved`: 디졸브를 켠 그리기인지.
	///
	/// # 돌려줌
	/// (정점, 조각) 앞머리 그림자 소스.
	///
	/// # 예제
	/// 앞머리 그림자 소스 읽기
	/// ```rust
	/// use vanilla::{ColorSpace, ToonRenderer};
	///
	/// let (vertex_source, fragment_source) = ToonRenderer::read_hair_shadow_program_sources(None, None, ColorSpace::Gamma, false, false, false, false);
	/// assert!(vertex_source.contains("hairShadowPosition"));
	/// assert!(fragment_source.contains("hairDepthTexture"));
	/// ```
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	pub fn read_hair_shadow_program_sources(material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, color_space: ColorSpace, is_morphed: bool, is_lod_faded: bool, is_alpha_tested: bool, is_dissolved: bool) -> (String, String) {
		let request = ShaderProgramRequest { pass: Some(ShaderPass::HairShadow), material: material.map(|material| material.get_material_base()), instance_layout, material_keyword_mask: if is_dissolved { Some(TOON_DRAW_FEATURE_DISSOLVE) } else { None }, is_morphed, is_lod_faded, is_alpha_tested, color_space: Some(color_space), ..ShaderProgramRequest::default() };
		read_toon_shader().read_program_sources(&request).map(|sources| (sources.vertex_shader, sources.fragment_shader)).unwrap_or_default()
	}

	//==============================================================================
	/// 생성. (기본 세 프로그램을 짓는다, 색 공간은 엔진의 것)
	///
	/// # 인자
	/// - `gl`: 그릴 GL 컨텍스트.
	///
	/// # 돌려줌
	/// 새 렌더러. 기본 프로그램이나 텍스처를 짓지 못하면 Err(오류 글).
	//==============================================================================
	pub fn new(gl: &crate::GlContext) -> Result<ToonRenderer, String> {
		ToonRenderer::new_with_options(gl, ToonRendererOptions::default())
	}

	//==============================================================================
	/// 꼴을 주어 생성. (원본 new ToonRenderer(gl, options), 기본 세 프로그램을 짓는다)
	/// - 색 공간은 생성 때 정하고 바뀌지 않는다. (get_color_space)
	///   Gamma(기본): 넘기는 색(꼭짓점 색, 틴트, 빛남 색, 데칼 색, 바깥선 색)과 색 텍스처는 sRGB 이고 바탕색, 틴트, 데칼은 sRGB 로 곱하고 섞은 뒤 pow(색, 2.2) 로 선형으로 바꿔 빛을 셈한다.
	///     화면에 낼 때 pow(1 / 2.2) 를 건다. (HDR 출력이면 선형 그대로)
	///   Linear: 색 텍스처를 sRGB 형식으로 올려 GPU 가 선형으로 풀고, 넘기는 색은 sRGB 표준 곡선(IEC 61966-2-1)으로 선형으로 바꿔 곱하고 섞는다. 화면에 낼 때 같은 곡선으로 sRGB 로 바꾼다.
	///     셰이더 소스마다 #define VANILLA_COLOR_SPACE_LINEAR 1 이 들어간다. (ToonPostProcess, ToonScreenOutline 도 같은 값으로 짓는다)
	///
	/// # 인자
	/// - `gl`: 그릴 GL 컨텍스트.
	/// - `options`: 색 공간. (ToonRendererOptions)
	///
	/// # 돌려줌
	/// 새 렌더러. 기본 프로그램이나 텍스처를 짓지 못하면 Err(오류 글).
	//==============================================================================
	pub fn new_with_options(gl: &crate::GlContext, options: ToonRendererOptions) -> Result<ToonRenderer, String> {
		let mut renderer = ToonRenderer::new_deferred(gl, options)?;
		renderer.ensure_default_program_set(gl)?;
		Ok(renderer)
	}

	//==============================================================================
	/// 툰의 기본 프로그램 셋이 있게 하기. (원본 readDefaultProgramSet, 짓기를 미룬 렌더러를 밖에 내주기 앞에 부른다)
	//==============================================================================
	pub(crate) fn ensure_default_program_set(&mut self, gl: &crate::GlContext) -> Result<(), String> {
		if !self.program_set_table.contains_key(&(0, 0, 0)) {
			let default_program_set = ToonRenderer::create_program_set(gl, None, None, self.renderer.color_space)?;
			self.program_set_table.insert((0, 0, 0), Some(default_program_set));
		}
		Ok(())
	}

	//==============================================================================
	/// 툰의 기본 프로그램 셋을 짓지 않고 생성. (원본 생성 옵션 isToonProgramDeferred, 셰이더를 든 재질만 그리는 렌더러, 툰으로 처음 그릴 때나 ensure_default_program_set 이 짓는다)
	/// - 기본 프로그램을 돌려주는 함수(get_solid_program, get_outline_program, get_depth_program)는 짓기 앞에 부르지 않는다. (gl 을 받지 않아 그 자리에서 짓지 못한다)
	//==============================================================================
	pub(crate) fn new_deferred(gl: &crate::GlContext, options: ToonRendererOptions) -> Result<ToonRenderer, String> {
		let color_space = options.color_space;
		let empty_shadow_texture = ToonRenderer::create_empty_shadow_texture(gl)?;
		let joint_block_buffer = JointBlockBuffer::new(gl)?;
		let white_texture = upload_texture(gl, 1, 1, &[255, 255, 255, 255], ToonTextureOptions { is_mipmapped: false, ..ToonTextureOptions::default() }, ColorSpace::Gamma)?;
		let mut renderer = Renderer3D::new();
		renderer.color_space = color_space;
		renderer.joint_block_buffer = Some(joint_block_buffer);
		Ok(ToonRenderer {
			renderer,
			program_set_table: HandleTable::default(),
			empty_shadow_texture,
			white_texture,
			light_set: ToonLightSet::new(),
			outline_color: [0.05, 0.05, 0.08, 1.0],
			is_hdr_output: false,
			shadow_input: None,
			outline_blocks: RefCell::new(BlockCache::new(OUTLINE_BLOCK_BINDING, OUTLINE_BLOCK_FLOAT_COUNT)),
			batch_slots: RefCell::new(Vec::new()),
			shadow_batch_slots: RefCell::new(Vec::new()),
			batch_slot_index: 0,
			point_light_list: RefCell::new(PointLightList::default()),
			released_material_id_list: RefCell::new(Vec::new()),
			unlisted_program_keys: std::collections::HashSet::new(),
			batch_data: RefCell::new(Vec::new()),
			instance_data: Vec::new(),
			is_instancing_reported: false,
			skinned_draw_list: Vec::new(),
			uniform_slot_table: RefCell::default(),
			uniform_serial: Cell::new(1),
			outline_distance_scale: [0.0, 0.5, 4.0],
			outline_fade_distance: [0.0, 0.0],
			local_shadow_input: None,
			received_shadow_version: 0,
			shadow_filter: ShadowFilter::Pcf3x3,
			is_shadow_enabled: true,
			is_local_shadow_enabled: true,
			is_shadow_extinction_enabled: true,
			is_shadow_extinction_quality_following: true,
			is_shadow_filter_quality_following: true,
			is_shadow_enabled_quality_following: true,
			is_local_shadow_enabled_quality_following: true,
			feature_quality_mask: 0,
			quality_draw_feature_mask: 0,
			quality_light_feature_mask: 0,
			environment_block_buffer: EnvironmentBlockBuffer::default(),
			bound_reflection_probe_texture: Cell::new(None),
			capture_state: None,
			is_backface_capture: false,
			sky_renderer: RefCell::new(None),
			is_feature_mask_quality_following: true,
			applied_quality_change_serial: None,
			shadow_depth_sampler: Cell::new(None),
			ambient_occlusion_input: None,
			ambient_occlusion_color: [0.0; 3],
			is_reflection_share_written: false,
			mesh_body_pass: ShaderPass::Forward,
			is_ambient_occlusion_multi_bounce: false,
			ambient_occlusion_program_table: HandleTable::default(),
			solid_variant_table: HandleTable::default(),
			mesh_program_table: HandleTable::default(),
			mesh_shader_table: RefCell::default(),
			depth_variant_table: HandleTable::default(),
			outline_variant_table: HandleTable::default(),
			fake_shadow_table: HandleTable::default(),
			hair_shadow_draw: None,
			hair_shadow_target: RefCell::new(HairShadowTarget::default()),
			program_cache: ShaderProgramCache::new(),
			shader: read_toon_shader(),
			feature_light_cache: Cell::new((0, u64::MAX, 0)),
			draw_bounds: DrawBounds::Unknown,
			known_material_block: None,
			builtin_sampler_memo: (0, 0, read_builtin_sampler_count(0, 0)),
			instance_buffer_shift: None,
			instance_buffer_offset: [0.0; 3],
			is_instance_origin_written: Cell::new(false),
			texture_shadow_input: None,
			direct_pass: None,
			direct_first_texture: None,
		})
	}

	//==============================================================================
	/// 세 프로그램 짓기. (짓지 못하면 Err, 몸 프로그램의 텍스처 유닛을 정해 둔다)
	//==============================================================================
	fn create_program_set(gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, color_space: ColorSpace) -> Result<ToonProgramSet, String> {
		let program_list = ToonRenderer::start_program_set(gl, material, instance_layout, color_space, 0, false)?;
		ToonRenderer::finish_program_set(gl, program_list)
	}

	//==============================================================================
	/// 세 프로그램의 컴파일 시작. (원본 startProgramList, 몸, 바깥선, 깊이 순서, is_deferred 면 결과를 확인하지 않고 맡기기만 한다, 아니면 짓고 확인한다)
	/// - 모든 갈래를 켠 몸이 샘플러 한도를 넘으면 몸은 짓지 않고 바깥선, 깊이 둘만 돌려준다. (기기에 따라 링크가 실패하니 어느 기기에서나 짓지 않고, 그리기마다 켠 갈래만 지은 몸으로 그린다)
	//==============================================================================
	fn start_program_set(gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, color_space: ColorSpace, program_slot: u32, is_deferred: bool) -> Result<Vec<ShaderProgram>, String> {
		let toon_shader = read_toon_shader();
		let mut program_list: Vec<ShaderProgram> = Vec::with_capacity(3);
		for request in ToonRenderer::create_program_set_requests(material, instance_layout, color_space, program_slot) {
			let result = ShaderProgramCache::start_program(gl, &toon_shader, &request, is_deferred);
			match result {
				Ok(program) => {
					program_list.push(program);
				}
				Err(error) => {
					ToonRenderer::delete_programs(gl, &program_list);
					return Err(error);
				}
			}
		}
		Ok(program_list)
	}

	//==============================================================================
	/// 기본 칸의 요청. (몸, 바깥선, 깊이 순서, 모든 갈래를 켠 몸이 샘플러 한도를 넘으면 몸은 뺀다)
	//==============================================================================
	fn create_program_set_requests<'r>(material: Option<&'r ToonMaterial>, instance_layout: Option<&'r ToonInstanceLayout>, color_space: ColorSpace, program_slot: u32) -> impl Iterator<Item = ShaderProgramRequest<'r>> {
		let request = ShaderProgramRequest { material: material.map(|material| material.get_material_base()), instance_layout, is_morphed: program_slot & TOON_DRAW_FEATURE_MORPH != 0, is_lod_faded: program_slot & TOON_DRAW_FEATURE_LOD_FADE != 0, color_space: Some(color_space), ..ShaderProgramRequest::default() };
		// 모든 갈래를 켠 몸이 샘플러 한도를 넘으면 짓지 않는다. (기기에 따라 링크가 실패하니 어느 기기에서나 짓지 않고, 그리기마다 켠 갈래만 지은 몸으로 그린다)
		let is_solid_over_limit = read_material_sampler_count(material) + TOON_FULL_BUILTIN_SAMPLER_COUNT > TOON_MAXIMUM_SOLID_SAMPLERS;
		let pass_list = [ShaderPass::Forward, ShaderPass::Outline, ShaderPass::ShadowCaster];
		pass_list.into_iter().skip(if is_solid_over_limit { 1 } else { 0 }).map(move |pass| ShaderProgramRequest { pass: Some(pass), ..request })
	}

	//==============================================================================
	/// 맡긴 세 프로그램 끝내기. (원본 createProgramSet 의 finishBuild 와 유니폼 정하기, 실패하면 셋 다 지우고 Err)
	/// - 둘이면 바깥선과 깊이다. (모든 갈래를 켠 몸이 샘플러 한도를 넘어 짓지 않았다, start_program_set)
	//==============================================================================
	fn finish_program_set(gl: &crate::GlContext, program_list: Vec<ShaderProgram>) -> Result<ToonProgramSet, String> {
		for (index, program) in program_list.iter().enumerate() {
			if let Err(error) = program.finish_build(gl) {
				// 실패한 프로그램은 finish_build 가 지웠다. 나머지를 지운다.
				for (other_index, other) in program_list.iter().enumerate() {
					if other_index != index {
						other.destroy(gl);
					}
				}
				return Err(error);
			}
		}
		let has_solid = program_list.len() == 3;
		let mut program_iterator = program_list.into_iter();
		let solid_program = if has_solid { program_iterator.next() } else { None };
		let (Some(outline_program), Some(depth_program)) = (program_iterator.next(), program_iterator.next()) else {
			return Err(String::from("셰이더 프로그램 셋이 아님"));
		};
		unsafe {
			let previous_program = crate::graphics3d::read_program_binding(gl);
			if let Some(solid_program) = solid_program.as_ref() {
				solid_program.use_program(gl);
				for (name, unit) in [("shadowTexture", SHADOW_TEXTURE_UNIT), ("baseColorTexture", BASE_COLOR_TEXTURE_UNIT), ("emissiveTexture", EMISSIVE_TEXTURE_UNIT), ("decalTexture", DECAL_TEXTURE_UNIT), ("rampTexture", RAMP_TEXTURE_UNIT), ("matcapTexture", MATCAP_TEXTURE_UNIT), ("localShadowTexture", LOCAL_SHADOW_TEXTURE_UNIT), ("angelRingTexture", ANGEL_RING_TEXTURE_UNIT), ("normalMapTexture", NORMAL_TEXTURE_UNIT), ("surfaceMaskTexture", MASK_TEXTURE_UNIT), ("shadeColorTexture", SHADE_COLOR_TEXTURE_UNIT), ("faceShadowTexture", FACE_SHADOW_TEXTURE_UNIT), ("controlTexture", CONTROL_TEXTURE_UNIT), ("uvMotionMaskTexture", UV_MOTION_MASK_TEXTURE_UNIT), ("matcapNormalTexture", MATCAP_NORMAL_TEXTURE_UNIT), ("hatchingTexture", HATCHING_TEXTURE_UNIT)] {
					gl.uniform_1_i32(solid_program.get_uniform_location(gl, name).as_ref(), unit as i32);
				}
				ToonRenderer::bind_frame_block(gl, solid_program);
				ToonRenderer::bind_uniform_block(gl, solid_program, MATERIAL_BLOCK_NAME, MATERIAL_BLOCK_BINDING);
			}
			for program in [&outline_program, &depth_program] {
				ToonRenderer::bind_frame_block(gl, program);
			}
			ToonRenderer::bind_uniform_block(gl, &outline_program, OUTLINE_BLOCK_NAME, OUTLINE_BLOCK_BINDING);
			crate::core::glstatecache::use_program(gl, previous_program);
		}
		Ok(ToonProgramSet {
			solid: solid_program.map(ToonProgramEntry::new),
			outline: ToonProgramEntry::new(outline_program),
			depth: ToonProgramEntry::new(depth_program),
		})
	}

	//==============================================================================
	/// 프로그램 여럿 지우기. (맡겨 두었다가 쓰지 않게 된 것, 짓다가 실패한 것)
	//==============================================================================
	fn delete_programs(gl: &crate::GlContext, program_list: &[ShaderProgram]) {
		for program in program_list {
			program.destroy(gl);
		}
	}

	//==============================================================================
	/// 프로그램의 프레임 블록을 바인딩 2 에 잇기. (원본 createProgramSet 의 bindBlock)
	//==============================================================================
	unsafe fn bind_frame_block(gl: &crate::GlContext, program: &ShaderProgram) {
		unsafe {
			ToonRenderer::bind_uniform_block(gl, program, FRAME_BLOCK_NAME, FRAME_BLOCK_BINDING);
		}
	}

	//==============================================================================
	/// 프로그램의 유니폼 블록을 바인딩 자리에 잇기. (원본 createProgramSet 의 bindBlock, 블록이 없으면 건너뛴다)
	//==============================================================================
	unsafe fn bind_uniform_block(gl: &crate::GlContext, program: &ShaderProgram, name: &str, binding: u32) {
		gl.set_device_program_uniform_block(program.get_program(), name, binding);
	}

	//==============================================================================
	/// 몸 프로그램 하나의 컴파일 시작. (원본 startSolidVariant, 모서리 어둠 몸이나 기능 갈래를 뺀 몸, is_deferred 면 결과를 확인하지 않고 맡기기만 한다)
	//==============================================================================
	fn start_solid_program(gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, keyword_masks: Option<(u32, u32)>, program_slot: u32, is_deferred: bool) -> Result<ShaderProgram, String> {
		let request = ToonRenderer::create_solid_request(material, instance_layout, is_ambient_occlusion, color_space, keyword_masks, program_slot);
		ShaderProgramCache::start_program(gl, &read_toon_shader(), &request, is_deferred)
	}

	//==============================================================================
	/// 몸 프로그램 하나의 요청. (keyword_masks 가 None 이면 모든 갈래를 켠 몸)
	//==============================================================================
	fn create_solid_request<'r>(material: Option<&'r ToonMaterial>, instance_layout: Option<&'r ToonInstanceLayout>, is_ambient_occlusion: bool, color_space: ColorSpace, keyword_masks: Option<(u32, u32)>, program_slot: u32) -> ShaderProgramRequest<'r> {
		ShaderProgramRequest { pass: Some(ShaderPass::Forward), material: material.map(|material| material.get_material_base()), instance_layout, material_keyword_mask: keyword_masks.map(|keyword_masks| keyword_masks.0), scene_keyword_mask: keyword_masks.map(|keyword_masks| keyword_masks.1), is_morphed: program_slot & TOON_DRAW_FEATURE_MORPH != 0, is_lod_faded: program_slot & TOON_DRAW_FEATURE_LOD_FADE != 0, is_ambient_occlusion, color_space: Some(color_space), ..ShaderProgramRequest::default() }
	}

	//==============================================================================
	/// 맡긴 몸 프로그램 끝내기. (원본 createProgramSet 의 baseProgramSet 이 있는 길과 prepareSolidProgram, 결과를 확인하고 텍스처 유닛과 모서리 어둠 유닛을 정해 둔다, 실패하면 지우고 Err)
	//==============================================================================
	fn finish_solid_entry(gl: &crate::GlContext, solid_program: ShaderProgram, is_ambient_occlusion: bool) -> Result<ToonProgramEntry, String> {
		solid_program.finish_build(gl)?;
		unsafe {
			let previous_program = crate::graphics3d::read_program_binding(gl);
			solid_program.use_program(gl);
			for (name, unit) in [("shadowTexture", SHADOW_TEXTURE_UNIT), ("baseColorTexture", BASE_COLOR_TEXTURE_UNIT), ("emissiveTexture", EMISSIVE_TEXTURE_UNIT), ("decalTexture", DECAL_TEXTURE_UNIT), ("rampTexture", RAMP_TEXTURE_UNIT), ("matcapTexture", MATCAP_TEXTURE_UNIT), ("localShadowTexture", LOCAL_SHADOW_TEXTURE_UNIT), ("angelRingTexture", ANGEL_RING_TEXTURE_UNIT), ("normalMapTexture", NORMAL_TEXTURE_UNIT), ("surfaceMaskTexture", MASK_TEXTURE_UNIT), ("shadeColorTexture", SHADE_COLOR_TEXTURE_UNIT), ("faceShadowTexture", FACE_SHADOW_TEXTURE_UNIT), ("controlTexture", CONTROL_TEXTURE_UNIT), ("uvMotionMaskTexture", UV_MOTION_MASK_TEXTURE_UNIT), ("matcapNormalTexture", MATCAP_NORMAL_TEXTURE_UNIT), ("hatchingTexture", HATCHING_TEXTURE_UNIT), ("ambientOcclusionTexture", AMBIENT_OCCLUSION_TEXTURE_UNIT)] {
				if !is_ambient_occlusion && name == "ambientOcclusionTexture" {
					continue;
				}
				gl.uniform_1_i32(solid_program.get_uniform_location(gl, name).as_ref(), unit as i32);
			}
			ToonRenderer::bind_frame_block(gl, &solid_program);
			ToonRenderer::bind_uniform_block(gl, &solid_program, MATERIAL_BLOCK_NAME, MATERIAL_BLOCK_BINDING);
			crate::core::glstatecache::use_program(gl, previous_program);
		}
		Ok(ToonProgramEntry::new(solid_program))
	}

	//==============================================================================
	/// 그림자 깊이 갈래 프로그램 하나의 컴파일 시작. (원본 startDepthVariant, 디졸브와 텍스처 좌표의 움직임은 재질 낱말의 그 비트로 넘긴다, is_deferred 면 결과를 확인하지 않고 맡기기만 한다)
	//==============================================================================
	fn start_depth_variant_program(gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, color_space: ColorSpace, program_slot: u32, depth_variant: u32, is_deferred: bool) -> Result<ShaderProgram, String> {
		let request = ToonRenderer::create_depth_request(material, instance_layout, color_space, program_slot, depth_variant);
		ShaderProgramCache::start_program(gl, &read_toon_shader(), &request, is_deferred)
	}

	//==============================================================================
	/// 그림자 깊이 프로그램 하나의 요청. (depth_variant 가 0 이면 기본 칸의 것)
	//==============================================================================
	fn create_depth_request<'r>(material: Option<&'r ToonMaterial>, instance_layout: Option<&'r ToonInstanceLayout>, color_space: ColorSpace, program_slot: u32, depth_variant: u32) -> ShaderProgramRequest<'r> {
		let material_keyword_mask = read_depth_variant_keyword_mask(depth_variant);
		ShaderProgramRequest { pass: Some(ShaderPass::ShadowCaster), material: material.map(|material| material.get_material_base()), instance_layout, material_keyword_mask, is_morphed: program_slot & TOON_DRAW_FEATURE_MORPH != 0, is_lod_faded: program_slot & TOON_DRAW_FEATURE_LOD_FADE != 0, is_alpha_tested: depth_variant & DEPTH_VARIANT_ALPHA_TEST != 0, color_space: Some(color_space), ..ShaderProgramRequest::default() }
	}

	//==============================================================================
	/// 맡긴 그림자 깊이 갈래나 가짜 그림자나 앞머리 그림자 프로그램 끝내기. (바탕 텍스처와 컨트롤 텍스처와 머리카락 깊이 판 유닛, 재질 블록, 프레임 블록을 정한다, 실패하면 지우고 Err)
	//==============================================================================
	fn finish_depth_variant_entry(gl: &crate::GlContext, depth_program: ShaderProgram) -> Result<ToonProgramEntry, String> {
		depth_program.finish_build(gl)?;
		unsafe {
			let previous_program = crate::graphics3d::read_program_binding(gl);
			depth_program.use_program(gl);
			for (name, unit) in [("baseColorTexture", BASE_COLOR_TEXTURE_UNIT), ("controlTexture", CONTROL_TEXTURE_UNIT), ("uvMotionMaskTexture", UV_MOTION_MASK_TEXTURE_UNIT), (HAIR_DEPTH_SAMPLER_NAME, HAIR_DEPTH_TEXTURE_UNIT)] {
				if let Some(location) = depth_program.get_uniform_location(gl, name) {
					gl.uniform_1_i32(Some(&location), unit as i32);
				}
			}
			ToonRenderer::bind_uniform_block(gl, &depth_program, MATERIAL_BLOCK_NAME, MATERIAL_BLOCK_BINDING);
			ToonRenderer::bind_frame_block(gl, &depth_program);
			crate::core::glstatecache::use_program(gl, previous_program);
		}
		Ok(ToonProgramEntry::new(depth_program))
	}

	//==============================================================================
	/// 그림자 깊이 갈래 프로그램이 있게 하기. (원본 readDepthVariantEntry, alpha_cutoff 나 디졸브를 준 그리기의 그림자 깊이, 처음 쓸 때 짓는다, 짓지 못하면 알리고 None 을 기억해 갈래 없는 그림자 깊이 칸으로 그린다)
	/// - 유니티 URP ShadowCaster 의 _ALPHATEST_ON 변형 꼴이다. 갈래를 켜지 않은 그리기는 지금 그림자 깊이 칸 그대로 쓴다. (비용과 화면 그대로)
	/// - 모서리 어둠 칸과 상관없이 기본 칸의 것이다. 짓기를 맡긴 것이 끝나지 않았으면 여기서 끝낸다. (갈래 없는 그림자로 대신 그리면 그림자 모양이 다르다)
	//==============================================================================
	fn ensure_depth_variant(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, program_slot: u32, depth_variant: u32) {
		let key = (material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), program_slot);
		if depth_variant == 0 || self.depth_variant_table.contains_key(&(key.0, key.1, key.2, depth_variant)) {
			return;
		}
		let started = match self.take_pending_solid(PendingKey::DepthVariant(key, depth_variant)) {
			Some(program) => {
				Ok(program)
			}
			None => {
				ToonRenderer::start_depth_variant_program(gl, material, instance_layout, self.renderer.color_space, program_slot, depth_variant, false)
			}
		};
		let name = ToonRenderer::read_program_name(material, (key.0, key.1));
		self.finish_depth_variant(gl, key, depth_variant, &name, started);
	}

	//==============================================================================
	/// 그림자 깊이 갈래 프로그램 끝내 칸에 넣기. (ensure_depth_variant 와 미리 짓기 한 걸음이 부른다)
	//==============================================================================
	fn finish_depth_variant(&mut self, gl: &crate::GlContext, key: (u32, u32, u32), depth_variant: u32, name: &str, started: Result<ShaderProgram, String>) {
		let entry = match started.and_then(|program| ToonRenderer::finish_depth_variant_entry(gl, program)) {
			Ok(entry) => {
				Some(entry)
			}
			Err(error) => {
				eprintln!("[ToonRenderer] 머티리얼 {} 의 그림자 깊이 갈래 {} (1 알파 시험, 2 디졸브, 4 텍스처 좌표의 움직임) 셰이더를 짓지 못해 갈래 없이 그림자를 그린다. {}", name, depth_variant, error);
				// 셰이더 탓이면 게임에 한 번 알리고 기억한다. 컨텍스트를 잃은 탓이면 기억하지 않고 되살린 뒤 다시 짓는다.
				if !crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}", name), &error) {
					return;
				}
				None
			}
		};
		self.depth_variant_table.insert((key.0, key.1, key.2, depth_variant), entry);
	}

	//==============================================================================
	/// 가짜 그림자 칸의 열쇠. (정점 조각이 없는 재질은 재질 없는 것과 같은 프로그램을 쓰게 머티리얼 번호 0, 원본 createFakeShadowRequest 의 chunkMaterial)
	//==============================================================================
	fn read_fake_shadow_key(request: &FakeShadowProgramRequest) -> (u32, u32, u32) {
		let material_id = request.material_base.filter(|material_base| !material_base.get_vertex_chunk().is_empty()).map(|material_base| material_base.get_id()).unwrap_or(0);
		(material_id, request.instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), request.program_slot)
	}

	//==============================================================================
	/// 가짜 그림자나 앞머리 그림자 프로그램 하나의 컴파일 시작. (is_deferred 면 결과를 확인하지 않고 맡기기만 한다)
	//==============================================================================
	fn start_fake_shadow_program(gl: &crate::GlContext, request: &FakeShadowProgramRequest, color_space: ColorSpace, is_deferred: bool) -> Result<ShaderProgram, String> {
		ShaderProgramCache::start_program(gl, &read_toon_shader(), &ToonRenderer::create_fake_shadow_request(request, color_space), is_deferred)
	}

	//==============================================================================
	/// 가짜 그림자나 앞머리 그림자 프로그램 하나의 요청. (툰 셰이더에서 짓는 것)
	//==============================================================================
	fn create_fake_shadow_request<'r>(request: &FakeShadowProgramRequest<'r>, color_space: ColorSpace) -> ShaderProgramRequest<'r> {
		let material = request.material_base.filter(|material_base| !material_base.get_vertex_chunk().is_empty());
		let material_keyword_mask = read_depth_variant_keyword_mask(request.shadow_variant);
		ShaderProgramRequest { pass: Some(read_fake_shadow_pass(request.shadow_variant)), material, instance_layout: request.instance_layout, material_keyword_mask, is_morphed: request.program_slot & TOON_DRAW_FEATURE_MORPH != 0, is_lod_faded: request.program_slot & TOON_DRAW_FEATURE_LOD_FADE != 0, is_alpha_tested: request.shadow_variant & DEPTH_VARIANT_ALPHA_TEST != 0, color_space: Some(color_space), ..ShaderProgramRequest::default() }
	}

	//==============================================================================
	/// 가짜 그림자나 앞머리 그림자 프로그램이 있게 하기. (원본 readFakeShadowEntry, 처음 쓸 때 짓는다, 미리 짓기가 맡긴 것이 있으면 그것을 끝내 쓴다, 짓지 못하면 알리고 None 을 기억한다)
	///
	/// # 돌려줌
	/// 칸의 열쇠.
	//==============================================================================
	fn ensure_fake_shadow(&mut self, gl: &crate::GlContext, request: &FakeShadowProgramRequest) -> FakeShadowProgramKey {
		if let Some((overlay_shader, material_base, program_request)) = self.create_mesh_overlay_request(request) {
			return FakeShadowProgramKey::Mesh(self.ensure_mesh_program(gl, &overlay_shader, material_base, &program_request));
		}
		let key = ToonRenderer::read_fake_shadow_key(request);
		let table_key = (key.0, key.1, key.2, request.shadow_variant);
		if self.fake_shadow_table.contains_key(&table_key) {
			return FakeShadowProgramKey::Toon(table_key);
		}
		let started = match self.take_pending_solid(PendingKey::FakeShadow(key, request.shadow_variant)) {
			Some(program) => {
				Ok(program)
			}
			None => {
				ToonRenderer::start_fake_shadow_program(gl, request, self.renderer.color_space, false)
			}
		};
		let name = ToonRenderer::read_fake_shadow_name(request, key);
		self.finish_fake_shadow(gl, table_key, &name, started);
		FakeShadowProgramKey::Toon(table_key)
	}

	//==============================================================================
	/// 셰이더를 든 재질의 알파 시험 가짜 그림자나 앞머리 그림자의 프로그램 요청. (원본 createFakeShadowRequest 의 재질 셰이더 갈래, 그 셰이더의 그림자 깊이에서 짓는다, 알파 시험이 아니면 None 이고 툰 셰이더의 것을 쓴다)
	///
	/// # 돌려줌
	/// (지을 셰이더, 재질, 요청).
	//==============================================================================
	fn create_mesh_overlay_request<'r>(&self, request: &FakeShadowProgramRequest<'r>) -> Option<(Rc<Shader>, &'r MaterialBase, ShaderProgramRequest<'r>)> {
		let mesh_material = request.mesh_material?;
		let shader = mesh_material.get_shader();
		let overlay_shader = read_mesh_overlay_shader(&shader)?;
		let table = self.read_mesh_shader_table(&shader);
		// 프로그램을 끝낼 때 재질 텍스처의 유닛을 재질 셰이더의 표로 정한다. (insert_mesh_program 이 셰이더 번호로 찾는다)
		self.mesh_shader_table.borrow_mut().entry(overlay_shader.get_id()).or_insert_with(|| table.clone());
		let material_base = mesh_material.get_material_base();
		let material_keyword_mask = table.read_depth_keyword_mask(mesh_material, self.get_color_space(), true, request.shadow_variant & DEPTH_VARIANT_DISSOLVE != 0, request.has_vertex_color);
		let program_request = self.create_mesh_program_request(material_base, request.instance_layout, read_fake_shadow_pass(request.shadow_variant), request.program_slot & TOON_DRAW_FEATURE_MORPH != 0, request.program_slot & TOON_DRAW_FEATURE_LOD_FADE != 0, true, false, material_keyword_mask, 0, IndirectMode::Hemisphere);
		Some((overlay_shader, material_base, program_request))
	}

	//==============================================================================
	/// 가짜 그림자 그리기의 프로그램. (ensure_fake_shadow 의 자리에서, 짓지 못했으면 None)
	//==============================================================================
	fn read_fake_shadow_program(&self, key: FakeShadowProgramKey) -> Option<&ShaderProgram> {
		match key {
			FakeShadowProgramKey::Toon(table_key) => {
				self.fake_shadow_table.get(&table_key)?.as_ref().map(|entry| &entry.program)
			}
			FakeShadowProgramKey::Mesh(program_key) => {
				self.mesh_program_table.get(&program_key)?.as_ref().map(|entry| &entry.program)
			}
		}
	}

	//==============================================================================
	/// 가짜 그림자 프로그램 이름. (실패를 알릴 때의 이름, 머티리얼 이름이 없으면 번호 둘)
	//==============================================================================
	fn read_fake_shadow_name(request: &FakeShadowProgramRequest, key: (u32, u32, u32)) -> String {
		request.material_base.map(|material_base| String::from(material_base.get_name())).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("{}/{}", key.0, key.1))
	}

	//==============================================================================
	/// 가짜 그림자 프로그램 끝내 칸에 넣기. (ensure_fake_shadow 와 미리 짓기 한 걸음이 부른다, 텍스처 유닛과 블록은 그림자 깊이 갈래와 같다)
	//==============================================================================
	fn finish_fake_shadow(&mut self, gl: &crate::GlContext, table_key: (u32, u32, u32, u32), name: &str, started: Result<ShaderProgram, String>) {
		let entry = match started.and_then(|program| ToonRenderer::finish_depth_variant_entry(gl, program)) {
			Ok(entry) => {
				Some(entry)
			}
			Err(error) => {
				let shadow_name = if table_key.3 & FAKE_SHADOW_VARIANT_HAIR != 0 { "앞머리 그림자" } else { "가짜 그림자" };
				eprintln!("[ToonRenderer] 머티리얼 {} 의 {} 셰이더를 짓지 못해 그리기를 건너뛴다. {}", name, shadow_name, error);
				// 셰이더 탓이면 게임에 한 번 알리고 기억한다. 컨텍스트를 잃은 탓이면 기억하지 않고 되살린 뒤 다시 짓는다.
				if !crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}", name), &error) {
					return;
				}
				None
			}
		};
		self.fake_shadow_table.insert(table_key, entry);
	}

	//==============================================================================
	/// 바깥선 갈래 프로그램 하나의 컴파일 시작. (원본 startOutlineVariant, is_deferred 면 결과를 확인하지 않고 맡기기만 한다)
	//==============================================================================
	fn start_outline_variant_program(gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, color_space: ColorSpace, program_slot: u32, outline_feature_mask: u32, is_deferred: bool) -> Result<ShaderProgram, String> {
		let request = ToonRenderer::create_outline_request(material, instance_layout, color_space, program_slot, outline_feature_mask);
		ShaderProgramCache::start_program(gl, &read_toon_shader(), &request, is_deferred)
	}

	//==============================================================================
	/// 갈래를 켠 바깥선 프로그램 하나의 요청.
	//==============================================================================
	fn create_outline_request<'r>(material: Option<&'r ToonMaterial>, instance_layout: Option<&'r ToonInstanceLayout>, color_space: ColorSpace, program_slot: u32, outline_feature_mask: u32) -> ShaderProgramRequest<'r> {
		ShaderProgramRequest { pass: Some(ShaderPass::Outline), material: material.map(|material| material.get_material_base()), instance_layout, material_keyword_mask: Some(outline_feature_mask), scene_keyword_mask: Some(0), is_morphed: program_slot & TOON_DRAW_FEATURE_MORPH != 0, is_lod_faded: program_slot & TOON_DRAW_FEATURE_LOD_FADE != 0, color_space: Some(color_space), ..ShaderProgramRequest::default() }
	}

	//==============================================================================
	/// 바깥선 갈래 프로그램이 있게 하기. (원본 readOutlineVariantEntry, 켠 바깥선 갈래만 넣은 바깥선, 처음 쓸 때 짓는다, 짓지 못하면 알리고 None 을 기억해 기본 바깥선 칸으로 그린다)
	/// - 유니티 셰이더 변형처럼 켠 갈래만 넣은 프로그램이다. 갈래를 쓰지 않는 그리기는 지금 바깥선 칸 그대로 쓴다. (비용과 화면 그대로)
	/// - 모서리 어둠 칸은 기본 칸의 것을 같이 쓴다. (바깥선, 그림자 깊이처럼)
	/// - 미리 짓기가 맡겨 둔 것이 있으면 그것을 끝내 쓴다. (갈래 없는 바깥선으로 대신 그리면 선이 다르다)
	//==============================================================================
	fn ensure_outline_variant(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, program_slot: u32, outline_feature_mask: u32) {
		let key = (material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), program_slot);
		if outline_feature_mask == 0 || self.outline_variant_table.contains_key(&(key.0, key.1, key.2, outline_feature_mask)) {
			return;
		}
		let started = match self.take_pending_solid(PendingKey::OutlineVariant(key, outline_feature_mask)) {
			Some(program) => {
				Ok(program)
			}
			None => {
				ToonRenderer::start_outline_variant_program(gl, material, instance_layout, self.renderer.color_space, program_slot, outline_feature_mask, false)
			}
		};
		let name = ToonRenderer::read_program_name(material, (key.0, key.1));
		self.finish_outline_variant(gl, key, outline_feature_mask, &name, started);
	}

	//==============================================================================
	/// 바깥선 갈래 프로그램 끝내 칸에 넣기. (ensure_outline_variant 와 미리 짓기 한 걸음이 부른다)
	//==============================================================================
	fn finish_outline_variant(&mut self, gl: &crate::GlContext, key: (u32, u32, u32), outline_feature_mask: u32, name: &str, started: Result<ShaderProgram, String>) {
		let finished = started.and_then(|program| {
			program.finish_build(gl)?;
			unsafe {
				let previous_program = crate::graphics3d::read_program_binding(gl);
				program.use_program(gl);
				for (name, unit) in [("outlineWidthTexture", OUTLINE_WIDTH_TEXTURE_UNIT), ("outlineColorTexture", OUTLINE_COLOR_TEXTURE_UNIT), ("baseColorTexture", BASE_COLOR_TEXTURE_UNIT), ("controlTexture", CONTROL_TEXTURE_UNIT), ("uvMotionMaskTexture", UV_MOTION_MASK_TEXTURE_UNIT)] {
					if let Some(location) = program.get_uniform_location(gl, name) {
						gl.uniform_1_i32(Some(&location), unit as i32);
					}
				}
				ToonRenderer::bind_frame_block(gl, &program);
				ToonRenderer::bind_uniform_block(gl, &program, OUTLINE_BLOCK_NAME, OUTLINE_BLOCK_BINDING);
				crate::core::glstatecache::use_program(gl, previous_program);
			}
			Ok(ToonProgramEntry::new(program))
		});
		let entry = match finished {
			Ok(entry) => {
				Some(entry)
			}
			Err(error) => {
				eprintln!("[ToonRenderer] 머티리얼 {} 의 바깥선 갈래 {} 셰이더를 짓지 못해 기본 바깥선으로 그린다. {}", name, outline_feature_mask, error);
				// 셰이더 탓이면 게임에 한 번 알리고 기억한다. 컨텍스트를 잃은 탓이면 기억하지 않고 되살린 뒤 다시 짓는다.
				if !crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}", name), &error) {
					return;
				}
				None
			}
		};
		self.outline_variant_table.insert((key.0, key.1, key.2, outline_feature_mask), entry);
	}

	//==============================================================================
	/// 디졸브 유니폼 올리고 컨트롤 텍스처 묶기. (원본 uploadDissolveUniforms, 디졸브 갈래를 넣은 몸, 바깥선, 그림자 깊이 프로그램이 같은 값을 읽는다, 같은 값이면 건너뛴다)
	//==============================================================================
	fn upload_dissolve_uniforms(&self, gl: &crate::GlContext, program: &ShaderProgram, options: &ToonDrawOptions) {
		// 가짜 그림자는 곱하는 색이 옅어지지 않으니 불투명한 그리기처럼 남김 0.5 에서 끊는다.
		let values = ToonDissolve::from_draw_options(options).read_uniform_values(is_transparent_draw(options) && !options.is_fake_shadow);
		for (index, name) in DISSOLVE_UNIFORM_NAMES.iter().enumerate() {
			let offset = index * 4;
			self.write_uniform_floats(gl, program, name, 4, [values[offset], values[offset + 1], values[offset + 2], values[offset + 3]]);
		}
		self.bind_texture_unit(gl, CONTROL_TEXTURE_UNIT, read_bound_control_texture(options));
	}

	//==============================================================================
	/// 텍스처 좌표 움직임의 유니폼 올리고 마스크 텍스처 묶기. (원본 uploadUvMotionUniforms, 그 갈래를 넣은 몸, 바깥선, 그림자 깊이 프로그램이 같은 값을 읽는다, 움직임을 주지 않은 그리기는 아무것도 하지 않는다)
	//==============================================================================
	fn upload_uv_motion_uniforms(&self, gl: &crate::GlContext, program: &ShaderProgram, options: &ToonDrawOptions) {
		let Some(uv_motion) = read_uv_motion(options) else {
			return;
		};
		let values = uv_motion.read_uniform_values();
		self.write_uniform_floats(gl, program, "uvMotion", 3, [values[0], values[1], values[2], 0.0]);
		self.write_uniform_floats(gl, program, "uvMotionBasis", 4, [values[3], values[4], values[5], values[6]]);
		self.bind_texture_unit(gl, UV_MOTION_MASK_TEXTURE_UNIT, uv_motion.mask_texture);
	}

	//==============================================================================
	/// 프로그램 이름. (실패를 알릴 때의 이름, 머티리얼 이름이 없으면 번호 둘)
	//==============================================================================
	fn read_program_name(material: Option<&ToonMaterial>, key: (u32, u32)) -> String {
		material.map(|material| String::from(material.get_name())).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("{}/{}", key.0, key.1))
	}

	//==============================================================================
	/// 맡긴 짓기 칸의 프로그램 캐시 열쇠. (툰 셰이더 번호로)
	//==============================================================================
	fn read_pending_program_key(&self, pending_key: PendingKey) -> ShaderProgramKey {
		pending_key.to_program_key(self.shader.get_id())
	}

	//==============================================================================
	/// 미리 짓기가 맡겨 둔 몸 프로그램 꺼내기. (원본 takePendingBuild, 꺼내면 맡긴 칸에서 빠진다, 없으면 None)
	//==============================================================================
	fn take_pending_solid(&self, pending_key: PendingKey) -> Option<ShaderProgram> {
		self.program_cache.take_pending_build(&self.read_pending_program_key(pending_key)).and_then(|pending_build| pending_build.program_list.into_iter().next())
	}

	//==============================================================================
	/// 모서리 어둠 몸 프로그램이 있게 하기. (원본 readProgramSetVariant 의 "/ao" 칸, 짓지 못하면 알리고 None 을 기억해 기본 칸으로 그린다)
	//==============================================================================
	fn ensure_ambient_occlusion_program(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, program_slot: u32) {
		let key = (material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), program_slot);
		if self.ambient_occlusion_program_table.contains_key(&key) {
			return;
		}
		// 모든 갈래를 켠 모서리 어둠 몸이 샘플러 한도를 넘으면 짓지 않는다. (칸은 두고 그리기마다 켠 갈래만 지은 몸으로 그린다, 원본 startProgramList 의 null 몸)
		if read_material_sampler_count(material) + TOON_FULL_BUILTIN_SAMPLER_COUNT + 1 > TOON_MAXIMUM_SOLID_SAMPLERS {
			if let Some(program) = self.take_pending_solid(PendingKey::AmbientOcclusion(key)) {
				program.destroy(gl);
			}
			self.ambient_occlusion_program_table.insert(key, Some(ToonAmbientOcclusionSet { solid: None }));
			return;
		}
		// 미리 짓기가 컴파일을 맡겨 둔 것이 있으면 그것을 끝내 쓴다. (아직 안 끝났으면 여기서 기다린다, 동작은 그 자리에서 짓는 것과 같다)
		let started = match self.take_pending_solid(PendingKey::AmbientOcclusion(key)) {
			Some(program) => {
				Ok(program)
			}
			None => {
				ToonRenderer::start_solid_program(gl, material, instance_layout, true, self.renderer.color_space, None, program_slot, false)
			}
		};
		let name = ToonRenderer::read_program_name(material, (key.0, key.1));
		self.finish_ambient_occlusion(gl, key, &name, started);
	}

	//==============================================================================
	/// 모서리 어둠 몸 프로그램 끝내 칸에 넣기. (ensure_ambient_occlusion_program 과 미리 짓기 한 걸음이 부른다)
	//==============================================================================
	fn finish_ambient_occlusion(&mut self, gl: &crate::GlContext, key: (u32, u32, u32), name: &str, started: Result<ShaderProgram, String>) {
		let entry = match started.and_then(|program| ToonRenderer::finish_solid_entry(gl, program, true)) {
			Ok(entry) => {
				Some(ToonAmbientOcclusionSet { solid: Some(entry) })
			}
			Err(error) => {
				eprintln!("[ToonRenderer] 머티리얼 {} 의 모서리 어둠 셰이더를 짓지 못해 모서리 어둠 없이 그린다. {}", name, error);
				// 컨텍스트를 잃은 탓이면 알리지도 기억하지도 않는다. (되살린 뒤 다시 짓는다)
				if !crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}/ao", name), &error) {
					return;
				}
				None
			}
		};
		self.ambient_occlusion_program_table.insert(key, entry);
	}

	//==============================================================================
	/// 그리기의 꼴이 켜는 몸 기능 갈래 비트. (품질이 덜거나 받는 그림자를 보기 앞, 칸 비트는 빼고, read_feature_mask 가 쓴다)
	//==============================================================================
	fn read_content_feature_mask(options: &ToonDrawOptions) -> u32 {
		#[cfg(test)]
		let is_alpha_tested = options.alpha_cutoff > 0.0 || KEEP_ALPHA_TEST_BRANCH.with(|flag| flag.get());
		#[cfg(not(test))]
		let is_alpha_tested = options.alpha_cutoff > 0.0;
		(if options.base_color_texture.is_some() { TOON_DRAW_FEATURE_BASE_TEXTURE } else { 0 })
			| (if options.emissive_texture.is_some() { TOON_DRAW_FEATURE_EMISSIVE_TEXTURE } else { 0 })
			| (if options.decal_texture.is_some() { TOON_DRAW_FEATURE_DECAL_TEXTURE } else { 0 })
			| (if options.matcap_texture.is_some() { TOON_DRAW_FEATURE_MATCAP } else { 0 })
			| (if options.angel_ring_texture.is_some() { TOON_DRAW_FEATURE_ANGEL_RING } else { 0 })
			| (if options.receives_shadow { TOON_DRAW_FEATURE_SHADOW } else { 0 })
			| (if options.normal_texture.is_some() { TOON_DRAW_FEATURE_NORMAL_MAP } else { 0 })
			| (if options.box_projection_scale > 0.0 { TOON_DRAW_FEATURE_BOX_PROJECTION } else { 0 })
			| (if options.mask_texture.is_some() { TOON_DRAW_FEATURE_MASK_TEXTURE } else { 0 })
			| (if options.shade_color_texture.is_some() { TOON_DRAW_FEATURE_SHADE_COLOR_TEXTURE } else { 0 })
			| (if options.face_shadow_texture.is_some() { TOON_DRAW_FEATURE_FACE_SHADOW_TEXTURE } else { 0 })
			| (if is_hair_highlight_given(options) { TOON_DRAW_FEATURE_HAIR_HIGHLIGHT } else { 0 })
			| (if is_hair_shifted(options) { TOON_DRAW_FEATURE_HAIR_SHIFT_TEXTURE } else { 0 })
			| (if is_alpha_tested { TOON_DRAW_FEATURE_ALPHA_TEST } else { 0 })
			| (if read_shade_grade_strength(options) > 0.0 { TOON_DRAW_FEATURE_SHADE_GRADE } else { 0 })
			| (if read_maximum_brightness(options) > 0.0 { TOON_DRAW_FEATURE_MAXIMUM_BRIGHTNESS } else { 0 })
			| (if is_vertex_shade_given(options) { TOON_DRAW_FEATURE_VERTEX_SHADE } else { 0 })
			| (if read_sun_direction_override(options).is_some() { TOON_DRAW_FEATURE_SUN_OVERRIDE } else { 0 })
			| (if is_ramp_row_controlled(options) { TOON_DRAW_FEATURE_RAMP_ROW_CONTROL } else { 0 })
			| (if is_matcap_transformed(options) { TOON_DRAW_FEATURE_MATCAP_TRANSFORM } else { 0 })
			| (if read_matcap_normal_texture(options).is_some() { TOON_DRAW_FEATURE_MATCAP_NORMAL_TEXTURE } else { 0 })
			| (if read_hatching_texture(options).is_some() { TOON_DRAW_FEATURE_HATCHING } else { 0 })
			| (if read_parallax_scale(options) != 0.0 { TOON_DRAW_FEATURE_PARALLAX } else { 0 })
			| (if is_emission_animated(options) { TOON_DRAW_FEATURE_EMISSION_ANIMATION } else { 0 })
			| (if read_dissolve_amount(options) > 0.0 { TOON_DRAW_FEATURE_DISSOLVE } else { 0 })
			| (if read_shadow_extinction(options) > 0.0 { TOON_DRAW_FEATURE_SHADOW_EXTINCTION } else { 0 })
			| (if read_draw_cull_mode(options) != CullMode::Back || (options.base_color_texture.is_some() && is_draw_alpha_ignored(options)) { TOON_DRAW_FEATURE_SURFACE_COVERAGE } else { 0 })
			| (if read_uv_motion(options).is_some() { TOON_DRAW_FEATURE_UV_MOTION } else { 0 })
	}

	//==============================================================================
	/// 그리기가 쓰는 몸 기능 갈래 비트. (원본 readFeatureMask, 그리기 낱말, 그리기 꼴의 비트에 모프 비트와 LOD 교차 페이드 비트를 더한다, 빛 낱말은 read_light_feature_mask)
	/// - is_shadow_received 는 해 그림자를 받는 때인지다. (그리기는 받을 그림자가 있는지, 미리 짓기는 그림자 판을 걸기 전에도 참, 원본 기본값 인자)
	/// - 그림자 입력이 없을 때 그림자 갈래를 빼면 원본 맥 크롬에서 툰 예제 하나(toonview)가 8 화소 1 단계 달라져(컴파일러가 식을 다르게 접음) 비트에 넣지 않는다. 그리기 꼴의 receives_shadow false 만 뺀다.
	///
	/// # 돌려줌
	/// 그리기 낱말. (모프 비트와 LOD 교차 페이드 비트를 뺀 나머지가 TOON_DRAW_FEATURE_ALL 이고 빛 낱말이 TOON_LIGHT_FEATURE_ALL 이면 전부 쓰는 그 칸의 기본 프로그램)
	//==============================================================================
	pub(crate) fn read_feature_mask(&self, options: &ToonDrawOptions, is_morphed: bool, is_shadow_received: bool) -> u32 {
		// 프로그램 칸 비트. (모프 가중치를 쓰는 그리기는 모프, 꼴의 lod_fade 가 1 보다 작은 그리기는 LOD 교차 페이드, 원본은 LOD 교차 페이드 비트를 그리기 기억 칸의 기능 비트에 둔다)
		let morph_mask = (if is_morphed { TOON_DRAW_FEATURE_MORPH } else { 0 }) | (if read_lod_fade(options.lod_fade) < 1.0 { TOON_DRAW_FEATURE_LOD_FADE } else { 0 });
		#[cfg(test)]
		if DISABLE_FEATURE_VARIANTS.with(|flag| flag.get()) {
			return TOON_DRAW_FEATURE_ALL | morph_mask;
		}
		let feature_mask = ToonRenderer::read_content_feature_mask(options);
		// 품질 항목 ToonFeatureMask 가 덜어 낸 갈래는 끈다. (그 갈래를 지운 몸 변형으로 그린다)
		let feature_mask = (feature_mask & !self.quality_draw_feature_mask) | morph_mask;
		// 그림자 꿰뚫음은 받을 그림자가 없거나 껐으면 끈다. 캐릭터 칸이 있는 판은 받는 몸이 모두 칸 자리로 읽는다. (receives_character_shadow 를 켠 그리기는 판을 걸기 전의 미리 짓기에서도 켠 것으로 본다)
		if feature_mask & TOON_DRAW_FEATURE_SHADOW == 0 || !is_shadow_received {
			return feature_mask & !TOON_DRAW_FEATURE_SHADOW_EXTINCTION;
		}
		let shadow_mask = if self.is_shadow_extinction_enabled { feature_mask } else { feature_mask & !TOON_DRAW_FEATURE_SHADOW_EXTINCTION };
		let is_character_shadow = self.read_active_shadow_input().map_or(options.receives_character_shadow, |shadow_input| shadow_input.character_input.is_some());
		if is_character_shadow { shadow_mask | TOON_DRAW_FEATURE_CHARACTER_SHADOW } else { shadow_mask }
	}

	//==============================================================================
	/// 툰 재질의 그리기 하나가 쓰는 몸의 그리기 낱말과 빛 낱말. (지금 받는 그림자와 빛과 품질로, 그리기와 셰이더 적기가 같이 쓴다)
	///
	/// # 인자
	/// - `options`: 그리기 꼴.
	/// - `is_morphed`: 모프 타깃을 넣은 칸인지.
	/// - `is_instanced`: 인스턴스로 그리는지. (라이트맵을 받지 않는다)
	//==============================================================================
	fn read_solid_feature_masks(&self, options: &ToonDrawOptions, is_morphed: bool, is_instanced: bool) -> (u32, u32) {
		let feature_mask = self.read_feature_mask(options, is_morphed, self.read_active_shadow_input().is_some());
		let light_set = options.light_set.unwrap_or(&self.light_set);
		let lightmap = light_set.get_light_environment().read_lightmap(options.lightmap_index).filter(|_| !is_instanced);
		let light_feature_mask = ToonRenderer::limit_lightmap_features(options.material, feature_mask, self.read_shadow_feature_mask(feature_mask, self.read_light_feature_mask(light_set, lightmap, self.is_ambient_occlusion_colored()), self.read_active_shadow_input().is_some()));
		(feature_mask, light_feature_mask)
	}

	//==============================================================================
	/// 빛 묶음이 켜는 몸 기능 비트. (원본 readLightFeatureMask, 빛 낱말, 마지막에 셈한 빛 묶음과 판 번호가 같으면 다시 셈하지 않는다)
	/// - is_ambient_occlusion_colored 는 모서리 어둠의 색을 받는 프레임인지다. (그리기는 지금 건 것, 미리 짓기는 후처리의 설정)
	///
	/// # 돌려줌
	/// 빛 낱말. (TOON_LIGHT_FEATURE_LIST 의 자리 i 가 비트 i)
	//==============================================================================
	pub(crate) fn read_light_feature_mask(&self, light_set: &ToonLightSet, lightmap: Option<&Lightmap>, is_ambient_occlusion_colored: bool) -> u32 {
		#[cfg(test)]
		if DISABLE_FEATURE_VARIANTS.with(|flag| flag.get()) {
			return TOON_LIGHT_FEATURE_ALL;
		}
		let occlusion_mask = if is_ambient_occlusion_colored { TOON_LIGHT_FEATURE_AMBIENT_OCCLUSION_COLOR } else { 0 };
		let (cached_id, cached_version, cached_mask) = self.feature_light_cache.get();
		if cached_id == light_set.get_id() && cached_version == light_set.get_version() {
			return cached_mask | read_environment_feature_mask(light_set, lightmap) | occlusion_mask;
		}
		let light_environment = light_set.get_light_environment();
		let light_response = light_set.get_light_response();
		let has_ramp_texture = light_response.get_ramp_texture().is_some();
		let is_specular = light_response.get_specular().strength > 0.0;
		let light_mask = (if has_ramp_texture { TOON_LIGHT_FEATURE_RAMP_TEXTURE } else { 0 })
			| (if light_response.get_shade_ramp().positions.len() >= 2 { TOON_LIGHT_FEATURE_SHADE_STOPS } else { 0 })
			| (if light_response.get_rim_light().power > 0.0 { TOON_LIGHT_FEATURE_RIM } else { 0 })
			| (if light_response.get_shade_rim_light().power > 0.0 { TOON_LIGHT_FEATURE_SHADE_RIM } else { 0 })
			| (if light_response.is_light_intensity_limited() { TOON_LIGHT_FEATURE_INTENSITY_LIMIT } else { 0 })
			| read_point_feature_mask(light_environment)
			| (if is_specular { TOON_LIGHT_FEATURE_SPECULAR } else { 0 })
			| read_ramp_feature_mask(light_response, has_ramp_texture, is_specular)
			| read_edge_light_feature_mask(light_response);
		self.feature_light_cache.set((light_set.get_id(), light_set.get_version(), light_mask));
		light_mask | read_environment_feature_mask(light_set, lightmap) | occlusion_mask
	}

	//==============================================================================
	/// 두 낱말에서 지울 갈래 이름들. (원본 readDisabledFeatures, TOON_FEATURE_DEFINE_LIST 차례, compose_toon_program_sources 의 disabled_features)
	//==============================================================================
	fn read_disabled_features(feature_mask: u32, light_feature_mask: u32) -> Vec<&'static str> {
		TOON_FEATURE_DEFINE_LIST.iter().filter(|name| {
			let is_enabled = match TOON_LIGHT_FEATURE_LIST.iter().position(|light_name| light_name == *name) {
				Some(index) => {
					light_feature_mask & (1 << index) != 0
				}
				None => {
					let index = TOON_DRAW_FEATURE_LIST.iter().position(|draw_name| draw_name == *name).expect("그리기 갈래 이름");
					feature_mask & TOON_DRAW_FEATURE_BIT_LIST[index] != 0
				}
			};
			!is_enabled
		}).copied().collect()
	}

	//==============================================================================
	/// 쓰는 기능 갈래만 남긴 몸 프로그램이 있게 하기. (원본 readSolidVariant, 없으면 짓고, 짓지 못하면 알리고 None 을 기억해 기본 몸 칸으로 그린다)
	//==============================================================================
	fn ensure_solid_variant(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, feature_mask: u32, light_feature_mask: u32) {
		if light_feature_mask & POINT_LIGHT_LIST_KEYWORD_BIT != 0 && self.ensure_listed_solid_variant(gl, material, instance_layout, is_ambient_occlusion, feature_mask, light_feature_mask) {
			return;
		}
		let light_feature_mask = light_feature_mask & !POINT_LIGHT_LIST_KEYWORD_BIT;
		// 모프 비트는 프로그램 칸이 이미 고른 것이다. (모프 칸이면 그 칸의 몸이 전부 켠 몸)
		if is_full_feature_mask(feature_mask, light_feature_mask) {
			return;
		}
		let program_slot = feature_mask & TOON_PROGRAM_SLOT_BITS;
		let key = (material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), is_ambient_occlusion, feature_mask, light_feature_mask);
		if self.solid_variant_table.contains_key(&key) {
			return;
		}
		// 점광 세 갈래를 좁힌 변형이 없고 넓힌 변형이 지어져 있으면 그것으로 그린다. (미리 짓기가 점광이 나타날 때를 위해 지은 것, 화면이 같다, read_variant 가 고른다)
		if !self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::Variant(key))) && self.read_wide_point_variant_key(key).is_some() {
			return;
		}
		// 모든 갈래를 켠 몸이 샘플러 한도를 넘어 없으면 기다릴 몸이 없다. (변형을 그 자리에서 끝내 쓴다)
		let is_fallback_ready = self.is_solid_fallback_ready(key);
		// 더하는 갈래를 켠 변형은 기본 몸에 그 갈래가 없어 대신 그리면 화면이 다르다. (맡기지 않고 그 자리에서 끝내 쓴다, 미리 짓기가 맡겨 둔 것은 그것을 끝낸다, 원본 isFallbackSame)
		let is_fallback_same = is_fallback_ready && feature_mask & TOON_DRAW_FEATURE_ADDED == 0 && light_feature_mask & TOON_LIGHT_FEATURE_ADDED == 0;
		if self.program_cache.is_async_build_active() && is_fallback_same && ToonRenderer::is_async_build_available(gl) {
			let pending_state = self.program_cache.get_pending_build(&self.read_pending_program_key(PendingKey::Variant(key))).map(|pending_build| pending_build.program_list.iter().all(|program| program.is_build_complete(gl)));
			match pending_state {
				Some(false) => {
					return; // 아직 짓는 중이면 전부 켠 기본 몸(같은 화면)으로 그리고 칸에 넣지 않는다. 다음 그리기에 다시 묻는다.
				}
				None => {
					// 처음 보는 변형은 컴파일만 맡기고 이번 프레임은 기본 몸으로 그려 프레임을 막지 않는다.
					if let Ok(program) = ToonRenderer::start_solid_program(gl, material, instance_layout, is_ambient_occlusion, self.renderer.color_space, Some((feature_mask, light_feature_mask)), program_slot, true) {
						self.program_cache.set_pending_build(self.read_pending_program_key(PendingKey::Variant(key)), ShaderPendingBuild { program_list: vec![program], name: ToonRenderer::read_program_name(material, (key.0, key.1)) });
						return;
					}
				}
				Some(true) => {}
			}
		}
		// 미리 짓기가 컴파일을 맡겨 둔 것이 있으면 그것을 끝내 쓴다.
		let started = match self.take_pending_solid(PendingKey::Variant(key)) {
			Some(program) => {
				Ok(program)
			}
			None => {
				ToonRenderer::start_solid_program(gl, material, instance_layout, is_ambient_occlusion, self.renderer.color_space, Some((feature_mask, light_feature_mask)), program_slot, false)
			}
		};
		let name = ToonRenderer::read_program_name(material, (key.0, key.1));
		self.finish_solid_variant(gl, key, &name, started);
	}

	//==============================================================================
	/// 물체마다의 점광 번호 목록을 도는 몸 프로그램이 있게 하기. (원본 readListedSolidVariant, ensure_solid_variant 의 점광이 많은 장면 길)
	/// - 짓는 동안은 이미 지은 보통 변형이나 전부 켠 기본 몸으로 그린다. 그 몸에는 고른 점광 여덟을 유니폼에 모아 올린다. (apply_draw_point_lights, 묶어 그린 인스턴스는 묶음 전체가 같은 여덟을 받는다)
	/// - 대신 그릴 몸이 없거나 찍기 모드면 그 자리에서 짓는다.
	///
	/// # 돌려줌
	/// 이 그리기에 더 지을 것이 없으면 true. (짓지 못해 보통 변형으로 그려야 하면 false)
	//==============================================================================
	fn ensure_listed_solid_variant(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_ambient_occlusion: bool, feature_mask: u32, light_feature_mask: u32) -> bool {
		let key = (material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), is_ambient_occlusion, feature_mask, light_feature_mask);
		if let Some(entry) = self.solid_variant_table.get(&key) {
			return entry.is_some();
		}
		let is_plain_ready = matches!(self.solid_variant_table.get(&(key.0, key.1, key.2, key.3, light_feature_mask & !POINT_LIGHT_LIST_KEYWORD_BIT)), Some(Some(_)));
		let is_added = feature_mask & TOON_DRAW_FEATURE_ADDED != 0 || light_feature_mask & TOON_LIGHT_FEATURE_ADDED != 0;
		let pending_key = self.read_pending_program_key(PendingKey::Variant(key));
		let program_slot = feature_mask & TOON_PROGRAM_SLOT_BITS;
		if self.program_cache.is_async_build_active() && (is_plain_ready || (!is_added && self.is_solid_fallback_ready(key))) {
			let pending_state = self.program_cache.get_pending_build(&pending_key).map(|pending_build| pending_build.program_list.iter().all(|program| program.is_build_complete(gl)));
			if pending_state == Some(false) {
				return true;
			}
			if pending_state.is_none() && ToonRenderer::is_async_build_available(gl) {
				if let Ok(program) = ToonRenderer::start_solid_program(gl, material, instance_layout, is_ambient_occlusion, self.renderer.color_space, Some((feature_mask, light_feature_mask)), program_slot, true) {
					self.program_cache.set_pending_build(pending_key, ShaderPendingBuild { program_list: vec![program], name: ToonRenderer::read_program_name(material, (key.0, key.1)) });
					return true;
				}
			}
		}
		let started = match self.take_pending_solid(PendingKey::Variant(key)) {
			Some(program) => {
				Ok(program)
			}
			None => {
				ToonRenderer::start_solid_program(gl, material, instance_layout, is_ambient_occlusion, self.renderer.color_space, Some((feature_mask, light_feature_mask)), program_slot, false)
			}
		};
		let name = ToonRenderer::read_program_name(material, (key.0, key.1));
		self.finish_solid_variant(gl, key, &name, started);
		matches!(self.solid_variant_table.get(&key), Some(Some(_)))
	}

	//==============================================================================
	/// 지어진 넓힌 점광 변형의 열쇠. (원본 readSolidVariant 의 넓힌 변형 고르기, 열쇠는 solid_variant_table 의 것)
	/// - 빛 낱말이 점광 고리를 켜고 세 갈래 가운데 하나라도 끈 것이고, 세 갈래를 모두 켠 변형이 지어져 있으면(짓다 실패한 것 빼고) 그 열쇠다. 아니면 None.
	//==============================================================================
	fn read_wide_point_variant_key(&self, key: (u32, u32, bool, u32, u32)) -> Option<(u32, u32, bool, u32, u32)> {
		let wide_light_feature_mask = read_wide_point_feature_mask(key.4);
		if wide_light_feature_mask == key.4 {
			return None;
		}
		let wide_key = (key.0, key.1, key.2, key.3, wide_light_feature_mask);
		match self.solid_variant_table.get(&wide_key) {
			Some(Some(_)) => {
				Some(wide_key)
			}
			_ => {
				None
			}
		}
	}

	//==============================================================================
	/// 변형을 짓는 동안 대신 그릴 모든 갈래를 켠 몸이 있는지. (원본 readSolidVariant 의 isFallbackReady, 열쇠는 solid_variant_table 의 것)
	/// - 모든 갈래를 켠 몸이 샘플러 한도를 넘어 짓지 않은 칸이면 false 다. (변형을 그 자리에서 끝내 쓰고, 짓지 못하면 그리기를 건너뛴다)
	//==============================================================================
	fn is_solid_fallback_ready(&self, key: (u32, u32, bool, u32, u32)) -> bool {
		let set_key = (key.0, key.1, key.3 & TOON_PROGRAM_SLOT_BITS);
		if key.2 {
			matches!(self.ambient_occlusion_program_table.get(&set_key), Some(Some(ToonAmbientOcclusionSet { solid: Some(_) })))
		}
		else {
			matches!(self.program_set_table.get(&set_key), Some(Some(ToonProgramSet { solid: Some(_), .. })))
		}
	}

	//==============================================================================
	/// 모든 갈래를 켠 몸이 샘플러 한도를 넘어 미리 짓지 않은 것 경고하기. (원본 warnFullBodySamplerLimit, 머티리얼마다 한 번)
	/// - 그리기는 켠 갈래만 지은 몸으로 되므로 오류가 아니다. (그리기 하나가 켠 갈래로도 넘으면 report_sampler_limit 이 오류로 알린다)
	//==============================================================================
	fn warn_full_body_sampler_limit(&mut self, material: Option<&ToonMaterial>) {
		let material_id = material.map(|material| material.get_id()).unwrap_or(0);
		// 알림 열쇠: 패스를 비워 그리기 하나의 알림(몸 패스)과 가른다.
		let key = ShaderProgramKey { material_id, instance_layout_id: 0, shader_id: self.shader.get_id(), pass: None, is_ambient_occlusion: false, is_morphed: false, is_lod_faded: false, is_alpha_tested: false, material_keyword_mask: None, scene_keyword_mask: 0, indirect_mode: crate::graphics3d::shader::IndirectMode::Hemisphere };
		if self.program_cache.is_sampler_limit_reported(&key) {
			return;
		}
		let material_sampler_count = read_material_sampler_count(material);
		let name = material.map(|material| String::from(material.get_name())).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("{}", material_id));
		eprintln!("[ToonRenderer] 머티리얼 {} 은 모든 기능을 켠 몸 셰이더의 샘플러가 {} 개로 한도 {} 개를 넘어 그 몸을 미리 짓지 않는다. 그리기마다 켠 기능만 넣은 몸을 처음 그릴 때 지어 그린다. (머티리얼 텍스처 {} 개, 내장 {} 개)", name, material_sampler_count + TOON_FULL_BUILTIN_SAMPLER_COUNT, TOON_MAXIMUM_SOLID_SAMPLERS, material_sampler_count, TOON_FULL_BUILTIN_SAMPLER_COUNT);
		self.program_cache.add_sampler_limit_report(key);
	}

	//==============================================================================
	/// 몸 조각 셰이더 샘플러 한도를 넘은 것 알리기. (원본 reportSamplerLimit, 머티리얼, 두 낱말, 모서리 어둠을 뺐는지마다 한 번, 엔진 오류 길 ShaderBuildFailed)
	/// - `is_ambient_occlusion_dropped`: 모서리 어둠을 더하면 넘어 모서리 어둠 없이 그릴 때 true. (아니면 그리기를 건너뜀)
	//==============================================================================
	fn report_sampler_limit(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, feature_mask: u32, light_feature_mask: u32, is_ambient_occlusion_dropped: bool) {
		let material_id = material.map(|material| material.get_id()).unwrap_or(0);
		// 알림 열쇠: 재질, 그리기 낱말(모프 비트 빼고), 빛 낱말, 모서리 어둠을 뺐는지. (몸 패스의 열쇠 꼴)
		let key = ShaderProgramKey { material_id, instance_layout_id: 0, shader_id: self.shader.get_id(), pass: Some(ShaderPass::Forward), is_ambient_occlusion: is_ambient_occlusion_dropped, is_morphed: false, is_lod_faded: false, is_alpha_tested: false, material_keyword_mask: Some(feature_mask & TOON_DRAW_FEATURE_ALL), scene_keyword_mask: light_feature_mask, indirect_mode: crate::graphics3d::shader::IndirectMode::Hemisphere };
		if self.program_cache.is_sampler_limit_reported(&key) {
			return;
		}
		let material_sampler_count = read_material_sampler_count(material);
		let mut builtin_names = read_builtin_sampler_names(feature_mask, light_feature_mask);
		if is_ambient_occlusion_dropped {
			builtin_names.push(String::from(TOON_AMBIENT_OCCLUSION_SAMPLER_NAME));
		}
		let total_count = material_sampler_count + builtin_names.len();
		let name = material.map(|material| String::from(material.get_name())).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("{}", material_id));
		let result = if is_ambient_occlusion_dropped { "모서리 어둠 없이 그린다" } else { "그리기를 건너뛴다" };
		let error = format!("ToonRenderer: 머티리얼 {} 의 몸 조각 셰이더 샘플러 {} 개가 한도 {} 개를 넘어 {}. (머티리얼 텍스처 {} 개, 내장 {} 개: {})", name, total_count, TOON_MAXIMUM_SOLID_SAMPLERS, result, material_sampler_count, builtin_names.len(), builtin_names.join(", "));
		eprintln!("[ToonRenderer] {}", error);
		// 컨텍스트를 잃은 탓이면 기억하지 않는다. (되살린 뒤 다시 알린다)
		if crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}", name), &error) {
			self.program_cache.add_sampler_limit_report(key);
		}
	}

	//==============================================================================
	/// 몸 변형을 그릴 칸 고르기. (원본 readBodyProgramSet, 샘플러 한도로)
	/// - 머티리얼 텍스처와 그 그리기가 켠 내장 샘플러를 더해 TOON_MAXIMUM_SOLID_SAMPLERS 를 넘으면 None 이다. (그리기를 건너뛴다)
	/// - 모서리 어둠 칸인데 모서리 어둠 샘플러를 더하면 넘으면 Some(false) 로 기본 칸(모서리 어둠 없음)을 고른다. (모서리 어둠 몸을 짓지 못한 머티리얼과 같은 꼴)
	///
	/// # 돌려줌
	/// 모서리 어둠 칸으로 그릴지. (is_ambient_occlusion 이 false 면 Some(false), 넘으면 None)
	//==============================================================================
	fn read_body_ambient_occlusion(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, is_ambient_occlusion: bool, feature_mask: u32, light_feature_mask: u32, is_reported: bool) -> Option<bool> {
		if (self.builtin_sampler_memo.0, self.builtin_sampler_memo.1) != (feature_mask, light_feature_mask) {
			self.builtin_sampler_memo = (feature_mask, light_feature_mask, read_builtin_sampler_count(feature_mask, light_feature_mask));
		}
		let sampler_count = read_material_sampler_count(material) + self.builtin_sampler_memo.2;
		if sampler_count > TOON_MAXIMUM_SOLID_SAMPLERS {
			if is_reported {
				self.report_sampler_limit(gl, material, feature_mask, light_feature_mask, false);
			}
			return None;
		}
		if is_ambient_occlusion && sampler_count + 1 > TOON_MAXIMUM_SOLID_SAMPLERS {
			if is_reported {
				self.report_sampler_limit(gl, material, feature_mask, light_feature_mask, true);
				self.renderer.frame_statistics.ambient_occlusion_skipped_draw_count += 1;
			}
			return Some(false);
		}
		Some(is_ambient_occlusion)
	}

	//==============================================================================
	/// 기능 갈래 몸 프로그램 끝내 칸에 넣기. (ensure_solid_variant 와 미리 짓기 한 걸음이 부른다)
	//==============================================================================
	fn finish_solid_variant(&mut self, gl: &crate::GlContext, key: (u32, u32, bool, u32, u32), name: &str, started: Result<ShaderProgram, String>) {
		let entry = match started.and_then(|program| ToonRenderer::finish_solid_entry(gl, program, key.2)) {
			Ok(mut entry) => {
				entry.is_shadow_depth_read = key.4 & TOON_LIGHT_FEATURE_SHADOW_COMPARE == 0 || key.3 & TOON_DRAW_FEATURE_SHADOW_EXTINCTION != 0;
				entry.feature_mask = key.3;
				entry.light_feature_mask = key.4 & !POINT_LIGHT_LIST_KEYWORD_BIT;
				// 재질 조각이 점광 유니폼을 직접 읽으면 보통 글로 지어져 목록을 돌지 않는다.
				entry.point_light_state.is_listed = key.4 & POINT_LIGHT_LIST_KEYWORD_BIT != 0 && pointlightlist::bind_program_blocks(gl, &entry.program);
				Some(entry)
			}
			Err(error) if key.4 & POINT_LIGHT_LIST_KEYWORD_BIT != 0 => {
				if gl.is_context_lost() {
					return; // 되살린 뒤 다시 짓는다.
				}
				eprintln!("[ToonRenderer] 기능 갈래 {}/{} 의 점광 번호 목록 몸을 짓지 못해 보통 몸으로 그린다. ({}) {}", key.3, key.4 & !POINT_LIGHT_LIST_KEYWORD_BIT, name, error);
				None
			}
			Err(error) => {
				if self.is_solid_fallback_ready(key) {
					eprintln!("[ToonRenderer] 기능 갈래 {}/{} 의 몸 셰이더를 짓지 못해 기본 몸 셰이더로 그린다. ({}) {}", key.3, key.4, name, error);
					// 컨텍스트를 잃은 탓이면 알리지도 기억하지도 않는다. (되살린 뒤 다시 짓는다)
					if !crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}/features{}/{}", name, key.3, key.4), &error) {
						return;
					}
				}
				else {
					// 기본 몸이 없으면 그리기를 건너뛴다. 셰이더 탓이면 게임에 한 번 알리고 기억하고, 컨텍스트를 잃은 탓이면 기억하지 않고 되살린 뒤 다시 짓는다. (원본 readSolidVariant)
					eprintln!("[ToonRenderer] 머티리얼 {} 의 기능 갈래 {}/{} 몸 셰이더를 짓지 못해 그리기를 건너뛴다. {}", name, key.3, key.4, error);
					if !crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}", name), &error) {
						return;
					}
				}
				None
			}
		};
		#[cfg(test)]
		BUILT_FEATURE_VARIANTS.with(|count| count.set(count.get() + 1));
		self.solid_variant_table.insert(key, entry);
	}

	//==============================================================================
	/// 머티리얼과 인스턴스 꼴의 프로그램이 있게 하기. (없으면 짓고, 짓지 못한 것은 알리고 None 을 기억해 다시 짓지 않는다, 있으면 true)
	//==============================================================================
	fn ensure_program_set(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, program_slot: u32) -> bool {
		let key = (material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), program_slot);
		if let Some(program_set) = self.program_set_table.get(&key) {
			return program_set.is_some();
		}
		// 미리 짓기가 컴파일을 맡겨 둔 것이 있으면 그것을 끝내 쓴다. (아직 안 끝났으면 여기서 기다린다, 동작은 그 자리에서 짓는 것과 같다)
		let pending_build = self.program_cache.take_pending_build(&self.read_pending_program_key(PendingKey::Set(key)));
		let started = match pending_build {
			Some(pending_build) => {
				Ok(pending_build.program_list)
			}
			None => {
				ToonRenderer::start_program_set(gl, material, instance_layout, self.renderer.color_space, program_slot, false)
			}
		};
		let name = ToonRenderer::read_program_name(material, (key.0, key.1));
		self.finish_program_set_entry(gl, key, &name, started)
	}

	//==============================================================================
	/// 세 프로그램 끝내 칸에 넣기. (ensure_program_set 과 미리 짓기 한 걸음이 부른다, 있으면 true)
	//==============================================================================
	fn finish_program_set_entry(&mut self, gl: &crate::GlContext, key: (u32, u32, u32), name: &str, started: Result<Vec<ShaderProgram>, String>) -> bool {
		let program_set = match started.and_then(|program_list| ToonRenderer::finish_program_set(gl, program_list)) {
			Ok(program_set) => {
				Some(program_set)
			}
			Err(error) => {
				eprintln!("[ToonRenderer] 머티리얼 {} 의 셰이더를 짓지 못했다. {}", name, error);
				// 셰이더 탓이면 게임에 한 번 알리고 기억한다. 컨텍스트를 잃은 탓이면 알리지도 기억하지도 않고, 되살린 뒤 다시 짓는다.
				if !crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}", name), &error) {
					return false;
				}
				None
			}
		};
		let is_created = program_set.is_some();
		self.program_set_table.insert(key, program_set);
		is_created
	}

	//==============================================================================
	/// 머티리얼 짓기. (셰이더 조각, toonmaterial.rs 머리말)
	///
	/// # 인자
	/// - `chunks`: 셰이더 조각. (name, uniform_chunk, surface_chunk, light_chunk, vertex_chunk, 빈 글이면 엔진의 빈 함수)
	///
	/// # 돌려줌
	/// 지은 머티리얼.
	//==============================================================================
	pub fn create_material(&self, chunks: ToonMaterialChunks) -> ToonMaterial {
		ToonMaterial::new(chunks)
	}

	//==============================================================================
	/// 툰 셰이더. (원본 getShader, ShaderLibrary 의 "vanilla/toon", 재질 키워드는 그리기 낱말, 장면 키워드는 빛 낱말)
	///
	/// # 돌려줌
	/// 툰 셰이더.
	///
	/// # 예제
	/// 렌더러의 셰이더로 그리기 낱말 이름을 비트로 바꾸기
	/// ```rust,no_run
	/// use vanilla::{ShaderLibrary, ToonRenderer};
	///
	/// fn check_shader(gl: &vanilla::GlContext) {
	/// 	let renderer = ToonRenderer::new(gl).unwrap();
	/// 	let shader = renderer.get_shader();
	/// 	assert_eq!(shader.get_id(), ShaderLibrary::find("vanilla/toon").unwrap().get_id());
	/// 	assert_eq!(shader.read_material_keyword_mask(&["alphaTest"]).unwrap(), 8192);
	/// }
	/// ```
	//==============================================================================
	pub fn get_shader(&self) -> &Shader {
		&self.shader
	}

	//==============================================================================
	/// 프로그램 캐시. (원본 getProgramCache, 맡긴 짓기, 비동기 짓기, 샘플러 한도 알림)
	///
	/// # 돌려줌
	/// 이 렌더러의 프로그램 캐시.
	///
	/// # 예제
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn check_cache(gl: &vanilla::GlContext) {
	/// 	let mut renderer = ToonRenderer::new(gl).unwrap();
	/// 	renderer.set_async_program_build(false);
	/// 	assert!(!renderer.get_program_cache().is_async_build());
	/// }
	/// ```
	//==============================================================================
	pub fn get_program_cache(&self) -> &ShaderProgramCache {
		&self.program_cache
	}

	//==============================================================================
	/// 컴파일을 맡기고 기본 몸으로 그리는 길을 쓸 수 있는지. (병렬 컴파일 확장이 있을 때, 시험은 FORCE_DEFERRED_PREWARM 으로도)
	//==============================================================================
	fn is_async_build_available(gl: &crate::GlContext) -> bool {
		#[cfg(test)]
		if FORCE_DEFERRED_PREWARM.with(|flag| flag.get()) {
			return true;
		}
		ShaderProgram::is_parallel_compile_supported(gl)
	}

	//==============================================================================
	/// 처음 보는 몸 변형을 맡기고 기본 몸으로 그릴지 정하기. (원본 setAsyncProgramBuild, 기본 true, 병렬 컴파일 확장이 없으면 이 값과 상관없이 그 자리에서 짓는다)
	/// - 품질 덜기(set_feature_quality_mask)를 건 동안 기본 몸으로 그리는 그리기는 덜어 낸 갈래의 값을 꺼 올린다. (짓는 동안의 화면이 덜어 낸 변형의 화면과 같다)
	///
	/// # 인자
	/// - `is_async`: true 면 장면 중간에 처음 보는 몸 변형을 그 자리에서 짓지 않고, 다 지어질 때까지 전부 켠 기본 몸(같은 화면, 품질 덜기가 지운 갈래는 끈 값으로)으로 그린다. false 면 그 자리에서 짓고 기다린다.
	///
	/// # 예제
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn configure(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_async_program_build(false);
	/// 	assert!(!renderer.is_async_program_build());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_async_program_build(&mut self, is_async: bool) {
		self.program_cache.set_async_build(is_async);
	}

	//==============================================================================
	/// 처음 보는 몸 변형을 맡기고 기본 몸으로 그리는지 읽기. (원본 isAsyncProgramBuild)
	///
	/// # 돌려줌
	/// 맡기고 기본 몸으로 그리면 true. (기본 true)
	///
	/// # 예제
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn read(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let renderer = ToonRenderer::new(gl)?;
	/// 	assert!(renderer.is_async_program_build());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn is_async_program_build(&self) -> bool {
		self.program_cache.is_async_build()
	}

	//==============================================================================
	/// 머티리얼의 프로그램을 미리 짓기. (처음 그릴 때의 멈춤을 피할 때, 짓지 못하면 false)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `material`: 미리 지을 머티리얼. (None 이면 기본 프로그램)
	/// - `instance_layout`: 함께 쓸 인스턴스 꼴. (None 이면 없음)
	/// - `is_morphed`: 모프 타깃을 넣은 프로그램 칸(몸, 바깥선, 그림자 깊이)을 지을지. (원본 기본 false, 모프 가중치를 쓸 모형은 true 로도 한 번 부른다)
	///
	/// # 돌려줌
	/// 짓지 못하면 false. (머티리얼 텍스처와 모든 갈래의 내장 샘플러를 더해 TOON_MAXIMUM_SOLID_SAMPLERS 를 넘어도 false 이고 무엇이 몇 개인지 콘솔에 경고한다, 이때 바깥선과 그림자 깊이는 짓고 몸은 그리기마다 켠 갈래만 지어 그린다)
	///
	/// # 예제
	/// 표정(모프 타깃)을 쓰는 캐릭터의 모프 프로그램까지 미리 짓기
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn prepare(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let is_ready = renderer.prepare_material(gl, None, None, false) && renderer.prepare_material(gl, None, None, true);
	/// 	assert!(is_ready, "morph program is not ready");
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn prepare_material(&mut self, gl: &crate::GlContext, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, is_morphed: bool) -> bool {
		if !self.ensure_program_set(gl, material, instance_layout, read_program_slot(is_morphed, false)) {
			return false;
		}
		if read_material_sampler_count(material) + TOON_FULL_BUILTIN_SAMPLER_COUNT > TOON_MAXIMUM_SOLID_SAMPLERS {
			self.warn_full_body_sampler_limit(material);
			return false;
		}
		true
	}

	//==============================================================================
	/// 그리기 줄에 담긴 것이 쓸 프로그램 변형을 그리지 않고 미리 짓기. (원본 prewarmDrawQueue, 유니티 ShaderVariantCollection.WarmUp, 언리얼 PSO 캐시 꼴)
	/// - 머티리얼, 인스턴스 꼴, 몸 기능 비트(빛 묶음과 그리기 꼴이 정함), 모서리 어둠 몸, 바깥선, 그림자 깊이를 그리기 줄이 그릴 때와 같은 열쇠로 짓는다.
	/// - 첫 그리기에서 처음 보는 조합의 프로그램을 짓느라 한 프레임이 끊기는 것을 불러오는 동안으로 옮긴다. 장면을 담은 뒤 첫 프레임 앞에서 한 번 부른다.
	/// - GL_KHR_parallel_shader_compile 이 있으면(웹은 같은 확장) 컴파일만 맡기고, 프레임마다 ToonProgramPrewarm::step 으로 끝났는지 물어 나눠 끝낸다. 없으면 이 호출 안에서 짓는다.
	/// - 미리 짓기가 끝나기 전에 그려도 된다. 아직 안 지어진 변형은 그 자리에서 지어 쓴다. (동작은 같다)
	/// - 그리기 줄이 쓰는 인스턴스 꼴이 생기면 그 꼴의 변형도 같은 열쇠로 짓는다. (ToonProgramRequest 의 instance_layout)
	/// - 모프 타깃이 있는 모형은 지금 가중치와 상관없이 모프를 넣은 것과 뺀 것을 둘 다 짓는다. (몸, 깊이 먼저 그리기, 바깥선 껍데기, 그림자 깊이, 몸 없이 껍데기나 그림자만, 선의 판에 그려지면 그 선의 판 주인의 모프 선의 판까지)
	///   모프 선의 판은 선의 판 주인(화면 공간 바깥선이나 모서리 어둠의 미리 그리기)이 든다. 맡기는 길에서는 컴파일을 맡겨 두고 처음 모프 그리기가 끝내 쓴다. (원본은 미리 짓기 걸음이 끝낸다, 러스트 미리 짓기는 선의 판 주인을 빌려 두지 않는다)
	/// - 바깥선 껍데기는 담은 것이 켠 바깥선 갈래(굵기 텍스처, 색 텍스처, 바탕색 섞기, 디졸브, 꼭짓점 깊이 밀기)를 넣은 것을 짓는다. 장면 중간에 켤 갈래는 그 꼴을 준 그리기 줄을 prewarm_draw_queue_with_options 의 queue_list 로 준다.
	/// - dissolve_mode 를 준 것은 지금 진행과 상관없이 디졸브를 넣은 것과 뺀 것을 둘 다 짓는다. (몸, 바깥선 껍데기, 그림자 깊이, 선의 판)
	/// - 몸마다 점광 고리 비트를 뒤집은 짝도 짓는다. (점광이 처음 나타나거나 모두 사라지는 프레임에 몸을 짓느라 끊기지 않게, 켜는 쪽은 점광 세 갈래를 모두 켠 넓은 변형이라 어떤 점광이 나타나도 그것으로 그린다)
	///
	/// # 인자
	/// - `gl`: 렌더러를 지은 GL 컨텍스트.
	/// - `queue`: 변형을 읽을 그리기 줄. (담은 것만 읽고 그리지 않는다)
	///
	/// # 돌려줌
	/// 미리 짓기의 진행. (is_ready, step, wait)
	///
	/// # 예제
	/// 장면을 담은 뒤 첫 프레임 앞에 변형을 미리 짓기
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonDrawQueue, ToonPartOptions, ToonRenderer};
	///
	/// fn prewarm(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.5, 16, 10, std::f64::consts::PI), &Matrix4::create_identity(), "#f0e8e0", ToonPartOptions::default());
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("empty mesh")?;
	/// 	let mut queue = ToonDrawQueue::new();
	/// 	queue.add_mesh(&mesh, &Matrix4::create_identity(), ToonDrawOptions { casts_shadow: false, ..ToonDrawOptions::default() });
	/// 	let mut prewarm = renderer.prewarm_draw_queue(gl, &queue);
	/// 	prewarm.wait(gl, &mut renderer);
	/// 	assert!(prewarm.is_ready());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn prewarm_draw_queue(&mut self, gl: &crate::GlContext, queue: &ToonDrawQueue) -> ToonProgramPrewarm {
		self.refresh_shadow_inputs(); // 건 뒤에 캐릭터 칸을 켠 판도 그 칸을 받는 변형으로 짓는다.
		if reachableprogram::is_recording() {
			queue.note_reachable_items(self);
			self.note_reachable_prewarm(&queue.list_light_sets(), &|renderer| {
				let mut request_list = queue.read_program_requests(gl, renderer, false);
				append_point_lights_twins(&mut request_list, renderer.quality_light_feature_mask);
				Some(request_list)
			});
		}
		let mut request_list = queue.read_program_requests(gl, self, false);
		append_point_lights_twins(&mut request_list, self.quality_light_feature_mask);
		let line_program_list = request_list.line_program_list.clone();
		self.prewarm_request_list(gl, request_list, &|is_deferred: bool| {
			queue.prepare_line_programs(gl, &line_program_list, is_deferred);
		})
	}

	//==============================================================================
	/// 그리기 줄에 담긴 것에 게임이 장면 중간에 쓸 조합까지 더해 미리 짓기. (원본 prewarmDrawQueue(queue, options), 유니티 ShaderVariantCollection 처럼 조합 목록을 준다)
	/// - 줄이 담은 변형에 options 의 빛 기능 조합, 빛 묶음, 다른 줄이 읽은 변형을 더해 지금 담기지 않은 것까지 같은 열쇠로 짓는다. 그 밖은 prewarm_draw_queue 와 같다.
	/// - 빛 기능 이름이 TOON_LIGHT_FEATURE_LIST(rampTexture 에서 shadowCompare 까지) 가운데 하나가 아니면 아무것도 짓지 않고 Err 로 돌려준다. (원본은 던진다)
	/// - shadow_filter_list 의 거르기마다 해 그림자를 받는 몸의 거르기 변형(softShadow, shadowCompare 비트)도 짓는다. (품질 단계를 바꾸는 프레임이 끊기지 않게)
	/// - 몸마다 점광 고리 비트를 뒤집은 짝도 짓는다. (점광이 처음 나타나거나 모두 사라지는 프레임이 끊기지 않게, prewarm_draw_queue 도 같다)
	///
	/// # 인자
	/// - `gl`: 렌더러를 지은 GL 컨텍스트.
	/// - `queue`: 변형을 읽을 그리기 줄.
	/// - `options`: 더 지을 조합 목록. (ToonProgramPrewarmOptions::default() 는 prewarm_draw_queue 와 같다)
	///
	/// # 돌려줌
	/// 미리 짓기의 진행. 잘못된 빛 기능 이름이면 Err.
	///
	/// # 예제
	/// 장면 중간에 켜질 림 라이트 조합까지 미리 짓기
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonDrawQueue, ToonPartOptions, ToonProgramPrewarmOptions, ToonRenderer};
	///
	/// fn prewarm(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.5, 16, 10, std::f64::consts::PI), &Matrix4::create_identity(), "#f0e8e0", ToonPartOptions::default());
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("empty mesh")?;
	/// 	let mut queue = ToonDrawQueue::new();
	/// 	queue.add_mesh(&mesh, &Matrix4::create_identity(), ToonDrawOptions { casts_shadow: false, ..ToonDrawOptions::default() });
	/// 	let rim: &[&str] = &["rim"];
	/// 	let rim_and_shade_rim: &[&str] = &["rim", "shadeRim"];
	/// 	let options = ToonProgramPrewarmOptions { light_feature_list: &[rim, rim_and_shade_rim], ..ToonProgramPrewarmOptions::default() };
	/// 	let mut prewarm = renderer.prewarm_draw_queue_with_options(gl, &queue, &options)?;
	/// 	prewarm.wait(gl, &mut renderer);
	/// 	assert!(prewarm.is_ready());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn prewarm_draw_queue_with_options<'x, 'a: 'x, 'q: 'x>(&mut self, gl: &crate::GlContext, queue: &ToonDrawQueue<'a>, options: &ToonProgramPrewarmOptions<'_, 'q>) -> Result<ToonProgramPrewarm, String> {
		self.refresh_shadow_inputs();
		if reachableprogram::is_recording() {
			let mut light_set_list = queue.list_light_sets();
			light_set_list.extend(options.light_set_list.iter().copied());
			queue.note_reachable_items(self);
			for other_queue in options.queue_list.iter() {
				other_queue.note_reachable_items(self);
				light_set_list.extend(other_queue.list_light_sets());
			}
			self.note_reachable_prewarm(&light_set_list, &|renderer| renderer.expand_prewarm_requests(gl, queue, options).ok());
		}
		let request_list = self.expand_prewarm_requests(gl, queue, options)?;
		let line_program_list = request_list.line_program_list.clone();
		Ok(self.prewarm_request_list(gl, request_list, &|is_deferred: bool| {
			queue.prepare_line_programs(gl, &line_program_list, is_deferred);
			for other_queue in options.queue_list.iter() {
				other_queue.prepare_line_programs(gl, &other_queue.read_line_program_list(options.dissolve), is_deferred);
			}
		}))
	}

	//==============================================================================
	/// 미리 지을 변형 목록 만들기. (원본 expandPrewarmRequests, 그리기 줄들이 읽은 것에 빛 낱말 조합을 곱한다, 같은 열쇠는 한 번만)
	//==============================================================================
	fn expand_prewarm_requests<'x, 'a: 'x, 'q: 'x>(&self, gl: &crate::GlContext, queue: &ToonDrawQueue<'a>, options: &ToonProgramPrewarmOptions<'_, 'q>) -> Result<ToonProgramRequests<'x>, String> {
		let mut added_mask_list: Vec<u32> = Vec::new(); // 요청이 이미 가진 빛 낱말에 더해 맞춰 볼 것. (light_feature_list)
		for name_list in options.light_feature_list.iter() {
			let mut light_mask = 0;
			for name in name_list.iter() {
				let Some(index) = TOON_LIGHT_FEATURE_LIST.iter().position(|feature_name| feature_name == name) else {
					return Err(format!("ToonRenderer::prewarm_draw_queue_with_options: 알 수 없는 빛 기능 이름 {} (rampTexture, shadeStops, rim, shadeRim, intensityLimit, pointSpot, pointDecay, pointRange, pointLights, specular, softShadow, shadowCompare, rampRows, specularRamp, rimShade, backlight, environmentDiffuse, lightProbeDiffuse, lightmapDiffuse, lightmapDirection, ambientOcclusionColor)", name));
				};
				light_mask |= 1 << index;
			}
			added_mask_list.push(light_mask);
		}
		let light_mask_list: Vec<u32> = options.light_set_list.iter().map(|light_set| self.read_light_feature_mask(light_set, None, false) & !TOON_LIGHT_FEATURE_SHADOW_BITS).collect(); // 빛 낱말을 이 값으로 바꿔 맞춰 볼 것. (light_set_list, 그림자 두 비트와 모서리 어둠의 색은 빛 묶음이 정하지 않아 요청의 것을 쓴다)
		let mut program_requests = queue.read_program_requests(gl, self, options.dissolve);
		let request_key = |request: &ToonProgramRequest| (request.material.map(|material| material.get_id()).unwrap_or(0), request.instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), request.feature_mask, request.light_feature_mask, request.is_morphed, request.read_depth_variant(), request.outline_feature_mask, request.is_lod_faded);
		let mut key_set: std::collections::HashSet<(u32, u32, Option<u32>, u32, bool, u32, u32, bool)> = program_requests.request_list.iter().map(request_key).collect();
		for other_queue in options.queue_list.iter() {
			let other_requests = other_queue.read_program_requests(gl, self, options.dissolve);
			program_requests.is_ambient_occlusion = program_requests.is_ambient_occlusion || other_requests.is_ambient_occlusion;
			program_requests.is_ambient_occlusion_colored = program_requests.is_ambient_occlusion_colored || other_requests.is_ambient_occlusion_colored;
			program_requests.mesh_request_list.extend(other_requests.mesh_request_list);
			program_requests.fake_shadow_request_list.extend(other_requests.fake_shadow_request_list);
			for request in other_requests.request_list {
				if key_set.insert(request_key(&request)) {
					program_requests.request_list.push(request);
				}
			}
		}
		let base_count = program_requests.request_list.len();
		for index in 0..base_count {
			let (material, instance_layout, base_mask, base_light_mask, is_morphed, is_lod_faded, is_shadow_alpha_tested, is_shadow_dissolved, outline_feature_mask) = {
				let request = &program_requests.request_list[index];
				let Some(base_mask) = request.feature_mask else {
					continue;
				};
				(request.material, request.instance_layout, base_mask, request.light_feature_mask, request.is_morphed, request.is_lod_faded, request.is_shadow_alpha_tested, request.is_shadow_dissolved, request.outline_feature_mask)
			};
			let mut light_feature_mask_list: Vec<u32> = Vec::new();
			for light_mask in light_mask_list.iter() {
				light_feature_mask_list.push(*light_mask | (base_light_mask & (TOON_LIGHT_FEATURE_SHADOW_BITS | TOON_LIGHT_FEATURE_AMBIENT_OCCLUSION_COLOR)));
			}
			for added_mask in added_mask_list.iter() {
				light_feature_mask_list.push(base_light_mask | added_mask);
			}
			if !options.shadow_filter_list.is_empty() && base_mask & TOON_DRAW_FEATURE_SHADOW != 0 {
				let mut base_mask_list = vec![base_light_mask];
				base_mask_list.extend_from_slice(&light_feature_mask_list);
				for shadow_filter in options.shadow_filter_list.iter() {
					for light_mask in base_mask_list.iter() {
						light_feature_mask_list.push(apply_shadow_filter_feature_bits(*light_mask, *shadow_filter));
					}
				}
			}
			for light_feature_mask in light_feature_mask_list {
				let expanded = ToonProgramRequest { material, instance_layout, feature_mask: Some(base_mask), light_feature_mask: trim_point_light_list(light_feature_mask & !self.quality_light_feature_mask), is_morphed, is_lod_faded, is_shadow_alpha_tested, is_shadow_dissolved, outline_feature_mask };
				if key_set.insert(request_key(&expanded)) {
					program_requests.request_list.push(expanded);
				}
			}
		}
		// 캐릭터 그림자 칸을 받는 짝. (options.character_shadow, 해 그림자를 받는 몸마다 그 갈래를 넣은 변형)
		if options.character_shadow {
			let pair_count = program_requests.request_list.len();
			for index in 0..pair_count {
				let request = &program_requests.request_list[index];
				let Some(feature_mask) = request.feature_mask.filter(|feature_mask| feature_mask & TOON_DRAW_FEATURE_SHADOW != 0 && feature_mask & TOON_DRAW_FEATURE_CHARACTER_SHADOW == 0) else {
					continue;
				};
				let paired = ToonProgramRequest { material: request.material, instance_layout: request.instance_layout, feature_mask: Some(feature_mask | TOON_DRAW_FEATURE_CHARACTER_SHADOW), light_feature_mask: request.light_feature_mask, is_morphed: request.is_morphed, is_lod_faded: request.is_lod_faded, is_shadow_alpha_tested: request.is_shadow_alpha_tested, is_shadow_dissolved: request.is_shadow_dissolved, outline_feature_mask: request.outline_feature_mask };
				if key_set.insert(request_key(&paired)) {
					program_requests.request_list.push(paired);
				}
			}
		}
		append_point_lights_twins(&mut program_requests, self.quality_light_feature_mask);
		// LOD 교차 페이드 짝. (options.lod_fade, 담은 것마다 디더를 넣은 칸과 몸 변형, 유니티 ShaderVariantCollection 에 LOD_FADE_CROSSFADE 를 켠 변형을 같이 넣는 꼴)
		if options.lod_fade {
			let faded_shadow_list: Vec<FakeShadowProgramRequest> = program_requests.fake_shadow_request_list.iter().filter(|request| request.program_slot & TOON_DRAW_FEATURE_LOD_FADE == 0).map(|request| FakeShadowProgramRequest { program_slot: request.program_slot | TOON_DRAW_FEATURE_LOD_FADE, ..*request }).collect();
			program_requests.fake_shadow_request_list.extend(faded_shadow_list);
			let pair_count = program_requests.request_list.len();
			for index in 0..pair_count {
				let request = &program_requests.request_list[index];
				if request.is_lod_faded {
					continue;
				}
				let faded = ToonProgramRequest { material: request.material, instance_layout: request.instance_layout, feature_mask: request.feature_mask.map(|feature_mask| feature_mask | TOON_DRAW_FEATURE_LOD_FADE), light_feature_mask: request.light_feature_mask, is_morphed: request.is_morphed, is_lod_faded: true, is_shadow_alpha_tested: request.is_shadow_alpha_tested, is_shadow_dissolved: request.is_shadow_dissolved, outline_feature_mask: request.outline_feature_mask };
				if key_set.insert(request_key(&faded)) {
					program_requests.request_list.push(faded);
				}
			}
		}
		Ok(program_requests)
	}

	//==============================================================================
	/// 미리 짓기 본체. (읽어 둔 변형 목록을 짓거나 맡긴다, prepare_line_morph 는 선의 판 주인의 모프 선의 판을 짓거나(false) 맡긴다(true))
	//==============================================================================
	fn prewarm_request_list(&mut self, gl: &crate::GlContext, request_list: ToonProgramRequests, prepare_line_morph: &dyn Fn(bool)) -> ToonProgramPrewarm {
		let is_ambient_occlusion = request_list.is_ambient_occlusion || self.ambient_occlusion_input.is_some();
		let is_ambient_occlusion_colored = request_list.is_ambient_occlusion_colored || self.is_ambient_occlusion_colored();
		#[cfg(test)]
		let is_forced_deferred = FORCE_DEFERRED_PREWARM.with(|flag| flag.get());
		#[cfg(not(test))]
		let is_forced_deferred = false;
		let is_prewarm_deferred = ShaderProgram::is_parallel_compile_supported(gl) || is_forced_deferred;
		let mesh_unit_list = self.start_mesh_prewarm(gl, &request_list.mesh_request_list, is_ambient_occlusion, is_ambient_occlusion_colored, is_prewarm_deferred);
		if !is_prewarm_deferred {
			for request in request_list.fake_shadow_request_list.iter() {
				self.ensure_fake_shadow(gl, request);
			}
			for request in request_list.request_list.iter() {
				let program_slot = read_program_slot(request.is_morphed, request.is_lod_faded);
				if !self.ensure_program_set(gl, request.material, request.instance_layout, program_slot) {
					continue;
				}
				self.ensure_depth_variant(gl, request.material, request.instance_layout, program_slot, request.read_depth_variant());
				self.ensure_outline_variant(gl, request.material, request.instance_layout, program_slot, request.outline_feature_mask);
				if is_ambient_occlusion {
					self.ensure_ambient_occlusion_program(gl, request.material, request.instance_layout, program_slot);
				}
				if let Some(feature_mask) = request.feature_mask {
					let key = (request.material.map(|material| material.get_id()).unwrap_or(0), request.instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), program_slot);
					let is_ambient_occlusion_set = is_ambient_occlusion && matches!(self.ambient_occlusion_program_table.get(&key), Some(Some(_)));
					// 샘플러 한도를 넘는 변형은 짓지 않고, 모서리 어둠을 더해야 넘는 것은 모서리 어둠 없는 변형을 짓는다. (알리지는 않는다)
					if let Some(is_ambient_occlusion_drawn) = self.read_body_ambient_occlusion(gl, request.material, is_ambient_occlusion_set, feature_mask, request.light_feature_mask, false) {
						self.ensure_solid_variant(gl, request.material, request.instance_layout, is_ambient_occlusion_drawn, feature_mask, request.light_feature_mask);
					}
				}
			}
			prepare_line_morph(false);
			return ToonProgramPrewarm { prewarm: ShaderProgramPrewarm::new(Vec::new()) };
		}
		let mut unit_list: Vec<PendingKey> = mesh_unit_list;
		for request in request_list.request_list.iter() {
			let program_slot = read_program_slot(request.is_morphed, request.is_lod_faded);
			let key = (request.material.map(|material| material.get_id()).unwrap_or(0), request.instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), program_slot);
			if !self.program_set_table.contains_key(&key) && !self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::Set(key))) {
				// 컨텍스트를 잃은 탓 같은 실패는 그릴 때 다시 짓고 알린다.
				if let Ok(program_list) = ToonRenderer::start_program_set(gl, request.material, request.instance_layout, self.renderer.color_space, program_slot, true) {
					self.program_cache.set_pending_build(self.read_pending_program_key(PendingKey::Set(key)), ShaderPendingBuild { program_list, name: ToonRenderer::read_program_name(request.material, (key.0, key.1)) });
					unit_list.push(PendingKey::Set(key));
				}
			}
			if is_ambient_occlusion && !self.ambient_occlusion_program_table.contains_key(&key) && !self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::AmbientOcclusion(key))) {
				if read_material_sampler_count(request.material) + TOON_FULL_BUILTIN_SAMPLER_COUNT + 1 > TOON_MAXIMUM_SOLID_SAMPLERS {
					// 모든 갈래를 켠 모서리 어둠 몸이 샘플러 한도를 넘으면 짓지 않고 칸만 둔다. (ensure_ambient_occlusion_program 과 같다)
					self.ambient_occlusion_program_table.insert(key, Some(ToonAmbientOcclusionSet { solid: None }));
				}
				else if let Ok(program) = ToonRenderer::start_solid_program(gl, request.material, request.instance_layout, true, self.renderer.color_space, None, program_slot, true) {
					self.program_cache.set_pending_build(self.read_pending_program_key(PendingKey::AmbientOcclusion(key)), ShaderPendingBuild { program_list: vec![program], name: ToonRenderer::read_program_name(request.material, (key.0, key.1)) });
					unit_list.push(PendingKey::AmbientOcclusion(key));
				}
			}
		}
		// 화면 공간 바깥선(또는 모서리 어둠의 미리 그리기)의 모프, 디졸브 선의 판. (선의 판 주인과 꼴마다 하나, 컴파일만 맡긴다)
		prepare_line_morph(true);
		for request in request_list.request_list.iter() {
			let Some(feature_mask) = request.feature_mask else {
				continue;
			};
			let light_feature_mask = request.light_feature_mask;
			if is_full_feature_mask(feature_mask, light_feature_mask) {
				continue;
			}
			// 샘플러 한도를 넘는 변형은 짓지 않고, 모서리 어둠을 더해야 넘는 것은 모서리 어둠 없는 변형을 짓는다. (read_body_ambient_occlusion 과 같은 셈)
			let sampler_count = read_material_sampler_count(request.material) + read_builtin_sampler_count(feature_mask, light_feature_mask);
			if sampler_count > TOON_MAXIMUM_SOLID_SAMPLERS {
				continue;
			}
			let is_ambient_occlusion_variant = is_ambient_occlusion && sampler_count < TOON_MAXIMUM_SOLID_SAMPLERS;
			let key = (request.material.map(|material| material.get_id()).unwrap_or(0), request.instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0));
			let variant_key = (key.0, key.1, is_ambient_occlusion_variant, feature_mask, light_feature_mask);
			if self.solid_variant_table.contains_key(&variant_key) {
				continue;
			}
			// 앞선 미리 짓기가 맡겨 두고 끝내지 않은 것은 이 미리 짓기가 끝낸다. (점광 고리 짝처럼 그리기가 바로 쓰지 않는 변형이 맡긴 채 남지 않게)
			if self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::Variant(variant_key))) {
				if !unit_list.contains(&PendingKey::Variant(variant_key)) {
					unit_list.push(PendingKey::Variant(variant_key));
				}
				continue;
			}
			if let Ok(program) = ToonRenderer::start_solid_program(gl, request.material, request.instance_layout, is_ambient_occlusion_variant, self.renderer.color_space, Some((feature_mask, light_feature_mask)), feature_mask & TOON_PROGRAM_SLOT_BITS, true) {
				self.program_cache.set_pending_build(self.read_pending_program_key(PendingKey::Variant(variant_key)), ShaderPendingBuild { program_list: vec![program], name: ToonRenderer::read_program_name(request.material, key) });
				unit_list.push(PendingKey::Variant(variant_key));
			}
		}
		// 알파 시험이나 디졸브 그림자 깊이와 바깥선 갈래. (그 꼴의 그리기가 있는 머티리얼과 인스턴스 꼴마다 하나, 기본 칸의 것)
		for request in request_list.request_list.iter() {
			let depth_variant = request.read_depth_variant();
			let outline_feature_mask = request.outline_feature_mask;
			if depth_variant == 0 && outline_feature_mask == 0 {
				continue;
			}
			let key = (request.material.map(|material| material.get_id()).unwrap_or(0), request.instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), read_program_slot(request.is_morphed, request.is_lod_faded));
			if matches!(self.program_set_table.get(&key), Some(None)) {
				continue;
			}
			let depth_key = PendingKey::DepthVariant(key, depth_variant);
			if depth_variant != 0 && !self.depth_variant_table.contains_key(&(key.0, key.1, key.2, depth_variant)) && !self.program_cache.has_pending_build(&self.read_pending_program_key(depth_key)) {
				if let Ok(program) = ToonRenderer::start_depth_variant_program(gl, request.material, request.instance_layout, self.renderer.color_space, key.2, depth_variant, true) {
					self.program_cache.set_pending_build(self.read_pending_program_key(depth_key), ShaderPendingBuild { program_list: vec![program], name: ToonRenderer::read_program_name(request.material, (key.0, key.1)) });
					unit_list.push(depth_key);
				}
			}
			let outline_key = PendingKey::OutlineVariant(key, outline_feature_mask);
			if outline_feature_mask != 0 && !self.outline_variant_table.contains_key(&(key.0, key.1, key.2, outline_feature_mask)) && !self.program_cache.has_pending_build(&self.read_pending_program_key(outline_key)) {
				if let Ok(program) = ToonRenderer::start_outline_variant_program(gl, request.material, request.instance_layout, self.renderer.color_space, key.2, outline_feature_mask, true) {
					self.program_cache.set_pending_build(self.read_pending_program_key(outline_key), ShaderPendingBuild { program_list: vec![program], name: ToonRenderer::read_program_name(request.material, (key.0, key.1)) });
					unit_list.push(outline_key);
				}
			}
		}
		// 가짜 그림자와 앞머리 그림자. (정점 조각, 인스턴스 꼴, 모프, 디더, 갈래마다 하나, 셰이더를 든 재질의 알파 시험은 그 재질의 프로그램 표에)
		for request in request_list.fake_shadow_request_list.iter() {
			if let Some((overlay_shader, material_base, program_request)) = self.create_mesh_overlay_request(request) {
				let key = ShaderProgramCache::read_program_key(&overlay_shader, &program_request);
				if self.mesh_program_table.contains_key(&key) || self.program_cache.has_pending_build(&key) {
					continue;
				}
				if let Ok(program) = ShaderProgramCache::start_program(gl, &overlay_shader, &program_request, true) {
					self.program_cache.set_pending_build(key, ShaderPendingBuild { program_list: vec![program], name: ToonRenderer::read_mesh_material_name(material_base) });
					unit_list.push(PendingKey::Mesh(key));
				}
				continue;
			}
			let key = ToonRenderer::read_fake_shadow_key(request);
			let fake_shadow_key = PendingKey::FakeShadow(key, request.shadow_variant);
			if self.fake_shadow_table.contains_key(&(key.0, key.1, key.2, request.shadow_variant)) || self.program_cache.has_pending_build(&self.read_pending_program_key(fake_shadow_key)) {
				continue;
			}
			if let Ok(program) = ToonRenderer::start_fake_shadow_program(gl, request, self.renderer.color_space, true) {
				self.program_cache.set_pending_build(self.read_pending_program_key(fake_shadow_key), ShaderPendingBuild { program_list: vec![program], name: ToonRenderer::read_fake_shadow_name(request, key) });
				unit_list.push(fake_shadow_key);
			}
		}
		if !unit_list.is_empty() {
			// 맡긴 컴파일과 링크 명령을 GPU 로 보낸다. (그리지 않는 프레임에는 명령이 저절로 흘러가지 않아 병렬 짓기가 시작되지 않을 수 있다)
			ToonRenderer::flush_prewarm(gl);
		}
		let program_unit_list: Vec<ShaderProgramKey> = unit_list.into_iter().map(|pending_key| self.read_pending_program_key(pending_key)).collect();
		let mut prewarm = ToonProgramPrewarm { prewarm: ShaderProgramPrewarm::new(program_unit_list) };
		prewarm.step(gl, self);
		prewarm
	}

	//==============================================================================
	/// 맡긴 채 끝내지 않은 프로그램 칸 수. (시험이 미리 짓기가 다 치웠는지 볼 때, 그 시험은 맥 CGL 컨텍스트로 도는 맥 전용이다)
	//==============================================================================
	#[cfg(all(test, target_os = "macos"))]
	pub(crate) fn get_pending_build_count(&self) -> usize {
		self.program_cache.get_pending_build_count()
	}

	//==============================================================================
	/// 맡긴 컴파일과 링크 명령을 GPU 로 보내기. (flush, 기다리지 않는다)
	//==============================================================================
	fn flush_prewarm(gl: &crate::GlContext) {
		#[cfg(test)]
		PREWARM_FLUSH_COUNT.with(|count| count.set(count.get() + 1));
		gl.flush_device();
	}

	//==============================================================================
	/// 미리 짓기 한 걸음. (원본 advancePrewarm, 컴파일이 끝난 것을 끝내 칸에 넣는다, 한 걸음에 PREWARM_FINISH_PER_STEP 개까지, 모두 끝내려면 budget 을 usize::MAX 로)
	//==============================================================================
	fn advance_prewarm_units(&mut self, gl: &crate::GlContext, unit_list: &mut Vec<PendingKey>, mut finish_budget: usize) -> bool {
		let mut index = 0;
		while index < unit_list.len() {
			let unit = unit_list[index];
			let is_done = match unit {
				PendingKey::Mesh(program_key) => {
					// 셰이더를 든 재질의 프로그램. (컴파일이 끝났으면 끝내 칸에 넣는다, 그릴 때 이미 끝냈거나 재질을 지웠으면 할 것이 없다)
					let is_complete = self.program_cache.get_pending_build(&program_key).map(|pending_build| finish_budget > 0 && pending_build.program_list.iter().all(|program| program.is_build_complete(gl)));
					if is_complete == Some(true) {
						self.finish_mesh_program(gl, program_key);
						finish_budget -= 1;
					}
					is_complete != Some(false)
				}
				PendingKey::FakeShadow(key, shadow_variant) => {
					// 가짜 그림자. (컴파일이 끝났으면 끝내 칸에 넣는다, 그릴 때 이미 끝냈거나 재질을 지웠으면 할 것이 없다)
					let program_key = self.read_pending_program_key(unit);
					let is_complete = self.program_cache.get_pending_build(&program_key).map(|pending_build| finish_budget > 0 && pending_build.program_list.iter().all(|program| program.is_build_complete(gl)));
					if is_complete == Some(true) {
						let taken_build = self.program_cache.take_pending_build(&program_key);
						if let Some(pending_build) = taken_build {
							if let Some(program) = pending_build.program_list.into_iter().next() {
								self.finish_fake_shadow(gl, (key.0, key.1, key.2, shadow_variant), &pending_build.name, Ok(program));
							}
						}
						finish_budget -= 1;
					}
					is_complete != Some(false)
				}
				PendingKey::Set(key) => {
					let is_complete = match self.program_cache.get_pending_build(&self.read_pending_program_key(unit)) {
						None => {
							None
						}
						Some(pending_build) => {
							Some(finish_budget > 0 && pending_build.program_list.iter().all(|program| program.is_build_complete(gl)))
						}
					};
					match is_complete {
						None => {
							true
						}
						Some(true) => {
							let taken_build = self.program_cache.take_pending_build(&self.read_pending_program_key(unit));
							if let Some(pending_build) = taken_build {
								self.finish_program_set_entry(gl, key, &pending_build.name, Ok(pending_build.program_list));
							}
							finish_budget -= 1;
							true
						}
						Some(false) => {
							false
						}
					}
				}
				PendingKey::AmbientOcclusion(key) => {
					let is_complete = match self.program_cache.get_pending_build(&self.read_pending_program_key(unit)) {
						None => {
							None
						}
						Some(pending_build) => {
							Some(finish_budget > 0 && pending_build.program_list.iter().all(|program| program.is_build_complete(gl)))
						}
					};
					match is_complete {
						None => {
							true
						}
						Some(true) => {
							let taken_build = self.program_cache.take_pending_build(&self.read_pending_program_key(unit));
							if let Some(pending_build) = taken_build {
								let program = pending_build.program_list.into_iter().next();
								if let Some(program) = program {
									self.finish_ambient_occlusion(gl, key, &pending_build.name, Ok(program));
								}
							}
							finish_budget -= 1;
							true
						}
						Some(false) => {
							false
						}
					}
				}
				PendingKey::DepthVariant(key, _) | PendingKey::OutlineVariant(key, _) => {
					// 알파 시험이나 디졸브 그림자 깊이, 바깥선 갈래. (기본 칸이 지어진 뒤 끝내 그 칸에 넣는다, 기본 칸을 짓지 못했으면 버린다)
					if !self.program_cache.has_pending_build(&self.read_pending_program_key(unit)) {
						true // 그릴 때 이미 끝냈거나 머티리얼을 지웠다.
					}
					else if self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::Set(key))) {
						false
					}
					else if !matches!(self.program_set_table.get(&key), Some(Some(_))) {
						// 쓰일 칸이 없다.
						let taken_build = self.program_cache.take_pending_build(&self.read_pending_program_key(unit));
						if let Some(pending_build) = taken_build {
							ToonRenderer::delete_programs(gl, &pending_build.program_list);
						}
						true
					}
					else {
						let is_complete = finish_budget > 0 && self.program_cache.get_pending_build(&self.read_pending_program_key(unit)).is_some_and(|pending_build| pending_build.program_list.iter().all(|program| program.is_build_complete(gl)));
						if is_complete {
							let taken_build = self.program_cache.take_pending_build(&self.read_pending_program_key(unit));
							if let Some(pending_build) = taken_build {
								if let Some(program) = pending_build.program_list.into_iter().next() {
									match unit {
										PendingKey::OutlineVariant(_, outline_feature_mask) => {
											self.finish_outline_variant(gl, key, outline_feature_mask, &pending_build.name, Ok(program));
										}
										PendingKey::DepthVariant(_, depth_variant) => {
											self.finish_depth_variant(gl, key, depth_variant, &pending_build.name, Ok(program));
										}
										_ => {}
									}
								}
							}
							finish_budget -= 1;
						}
						is_complete
					}
				}
				PendingKey::Variant(variant_key) => {
					let set_key = (variant_key.0, variant_key.1, variant_key.3 & TOON_PROGRAM_SLOT_BITS);
					let is_set_waiting = self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::Set(set_key)));
					let is_ambient_occlusion_waiting = variant_key.2 && self.program_cache.has_pending_build(&self.read_pending_program_key(PendingKey::AmbientOcclusion(set_key)));
					if !self.program_cache.has_pending_build(&self.read_pending_program_key(unit)) {
						true // 그릴 때 이미 끝냈거나 머티리얼을 지웠다.
					}
					else if is_set_waiting || is_ambient_occlusion_waiting {
						false
					}
					else if !matches!(self.program_set_table.get(&set_key), Some(Some(_))) || (variant_key.2 && !matches!(self.ambient_occlusion_program_table.get(&set_key), Some(Some(_)))) {
						// 쓰일 몸이 없다. (기본 칸이나 모서리 어둠 몸을 짓지 못했다)
						let taken_build = self.program_cache.take_pending_build(&self.read_pending_program_key(unit));
							if let Some(pending_build) = taken_build {
							ToonRenderer::delete_programs(gl, &pending_build.program_list);
						}
						true
					}
					else {
						let is_complete = finish_budget > 0 && self.program_cache.get_pending_build(&self.read_pending_program_key(unit)).is_some_and(|pending_build| pending_build.program_list.iter().all(|program| program.is_build_complete(gl)));
						if is_complete {
							let taken_build = self.program_cache.take_pending_build(&self.read_pending_program_key(unit));
							if let Some(pending_build) = taken_build {
								if let Some(program) = pending_build.program_list.into_iter().next() {
									self.finish_solid_variant(gl, variant_key, &pending_build.name, Ok(program));
								}
							}
							finish_budget -= 1;
						}
						is_complete
					}
				}
			};
			if is_done {
				unit_list.remove(index);
			}
			else {
				index += 1;
			}
		}
		if !unit_list.is_empty() {
			// 그리지 않는 프레임에도 맡긴 짓기가 나아가게 명령을 보낸다.
			ToonRenderer::flush_prewarm(gl);
		}
		unit_list.is_empty()
	}

	//==============================================================================
	/// 재질의 가짜 그림자 프로그램 지우기. (모든 인스턴스 꼴과 갈래의 것, delete_material 과 delete_mesh_material 이 부른다)
	//==============================================================================
	fn delete_fake_shadow_programs(&mut self, gl: &crate::GlContext, material_id: u32) {
		let key_list: Vec<(u32, u32, u32, u32)> = self.fake_shadow_table.keys().filter(|key| key.0 == material_id).copied().collect();
		for key in key_list {
			if let Some(Some(entry)) = self.fake_shadow_table.remove(&key) {
				entry.program.destroy(gl);
				self.uniform_slot_table.get_mut().remove(&entry.program.get_program());
			}
		}
	}

	//==============================================================================
	/// 머티리얼의 프로그램 지우기. (모든 인스턴스 꼴의 것, 다시 그리면 새로 짓는다)
	///
	/// # 인자
	/// - `gl`: 프로그램을 지은 GL 컨텍스트.
	/// - `material`: 프로그램을 지울 머티리얼.
	//==============================================================================
	pub fn delete_material(&mut self, gl: &crate::GlContext, material: &ToonMaterial) {
		self.delete_material_programs(gl, material.get_id());
	}

	//==============================================================================
	/// 머티리얼의 프로그램 지우기를 다음 프레임의 시작에 맡기기. (렌더러를 빌려만 쓰는 자리에서 부른다)
	//==============================================================================
	pub(crate) fn release_material(&self, material: &ToonMaterial) {
		self.released_material_id_list.borrow_mut().push(material.get_id());
	}

	//==============================================================================
	/// 번호가 이것인 머티리얼로 지은 프로그램 칸의 수. (시험이 본다)
	//==============================================================================
	#[cfg(test)]
	pub(crate) fn count_material_programs(&self, material_id: u32) -> usize {
		let mut count = self.program_set_table.keys().filter(|key| key.0 == material_id).count();
		count += self.solid_variant_table.keys().filter(|key| key.0 == material_id).count();
		count += self.depth_variant_table.keys().filter(|key| key.0 == material_id).count();
		count + self.outline_variant_table.keys().filter(|key| key.0 == material_id).count()
	}

	//==============================================================================
	/// 번호가 이것인 머티리얼의 프로그램 지우기.
	//==============================================================================
	fn delete_material_programs(&mut self, gl: &crate::GlContext, material_id: u32) {
		// 미리 짓기가 맡겨 둔 것도 지운다.
		self.program_cache.delete_material_pending_builds(gl, material_id);
		self.delete_fake_shadow_programs(gl, material_id);
		let depth_variant_key_list: Vec<(u32, u32, u32, u32)> = self.depth_variant_table.keys().filter(|key| key.0 == material_id).copied().collect();
		for depth_variant_key in depth_variant_key_list {
			if let Some(Some(entry)) = self.depth_variant_table.remove(&depth_variant_key) {
				entry.program.destroy(gl);
				self.uniform_slot_table.get_mut().remove(&entry.program.get_program());
			}
		}
		let mut key_list: Vec<(u32, u32, u32)> = self.program_set_table.keys().filter(|key| key.0 == material_id).copied().collect();
		key_list.extend(self.ambient_occlusion_program_table.keys().filter(|key| key.0 == material_id && !self.program_set_table.contains_key(key)).copied());
		for key in key_list {
			if let Some(Some(program_set)) = self.program_set_table.remove(&key) {
				ToonRenderer::delete_program_set(gl, &program_set);
				// 지운 프로그램의 이름은 GL 이 다시 줄 수 있어 기억한 유니폼 값도 버린다.
				let uniform_slot_table = self.uniform_slot_table.get_mut();
				for program in program_set.solid.iter().chain([&program_set.outline, &program_set.depth]).map(|entry| &entry.program) {
					uniform_slot_table.remove(&program.get_program());
				}
			}
			let variant_key_list: Vec<(u32, u32, bool, u32, u32)> = self.solid_variant_table.keys().filter(|variant_key| variant_key.0 == key.0 && variant_key.1 == key.1).copied().collect();
			for variant_key in variant_key_list {
				if let Some(Some(entry)) = self.solid_variant_table.remove(&variant_key) {
					entry.program.destroy(gl);
					self.uniform_slot_table.get_mut().remove(&entry.program.get_program());
				}
			}
			let outline_variant_key_list: Vec<(u32, u32, u32, u32)> = self.outline_variant_table.keys().filter(|variant_key| variant_key.0 == key.0 && variant_key.1 == key.1 && variant_key.2 == key.2).copied().collect();
			for variant_key in outline_variant_key_list {
				if let Some(Some(entry)) = self.outline_variant_table.remove(&variant_key) {
					entry.program.destroy(gl);
					self.uniform_slot_table.get_mut().remove(&entry.program.get_program());
				}
			}
			// 모서리 어둠 칸은 몸만 제 것이다. (바깥선과 그림자 깊이는 기본 칸이 지운다)
			if let Some(Some(ToonAmbientOcclusionSet { solid: Some(entry) })) = self.ambient_occlusion_program_table.remove(&key) {
				entry.program.destroy(gl);
				self.uniform_slot_table.get_mut().remove(&entry.program.get_program());
			}
		}
	}

	//==============================================================================
	/// 셰이더를 든 재질의 프로그램 지우기. (재질 조각이 있는 재질의 것, 다시 그리면 새로 짓는다, 원본은 deleteMaterial 이 툰 재질과 같이 받는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh_material`: 재질.
	//==============================================================================
	pub fn delete_mesh_material(&mut self, gl: &crate::GlContext, mesh_material: &dyn MeshMaterial) {
		let material_id = mesh_material.get_material_base().get_id();
		self.program_cache.delete_material_pending_builds(gl, material_id);
		self.delete_fake_shadow_programs(gl, material_id);
		self.unlisted_program_keys.retain(|key| key.material_id != material_id);
		let key_list: Vec<ShaderProgramKey> = self.mesh_program_table.keys().filter(|key| key.material_id == material_id).copied().collect();
		for key in key_list {
			if let Some(Some(entry)) = self.mesh_program_table.remove(&key) {
				entry.program.destroy(gl);
				self.uniform_slot_table.get_mut().remove(&entry.program.get_program());
			}
		}
	}

	//==============================================================================
	/// 셰이더를 든 재질의 프로그램을 미리 짓기. (지금 장면(기본 빛 묶음, 받는 그림자)이 켜는 변형 하나, 원본은 prepareMaterial 이 툰 재질과 같이 받는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh_material`: 재질.
	/// - `instance_layout`: 영구 인스턴스 버퍼의 꼴. (없으면 None)
	/// - `is_morphed`: 모프 타깃을 넣은 프로그램인지.
	///
	/// # 돌려줌
	/// 지었으면 true. (짓지 못했거나 샘플러 한도를 넘으면 false)
	///
	/// # 예제
	/// 불러오는 화면에서 재질 짓기
	/// ```rust,no_run
	/// use vanilla::{GlContext, LitMaterial, LitMaterialOptions, ToonRenderer};
	///
	/// fn prepare(gl: &GlContext, renderer: &mut ToonRenderer) -> LitMaterial {
	/// 	let material = LitMaterial::new_with_options(LitMaterialOptions { roughness_factor: 0.4, ..LitMaterialOptions::default() });
	/// 	assert!(renderer.prepare_mesh_material(gl, &material, None, false));
	/// 	material
	/// }
	/// ```
	//==============================================================================
	pub fn prepare_mesh_material(&mut self, gl: &crate::GlContext, mesh_material: &dyn MeshMaterial, instance_layout: Option<&ToonInstanceLayout>, is_morphed: bool) -> bool {
		if reachableprogram::is_recording() {
			self.note_reachable_mesh(&reachablevariants::ReachableMeshDraw { mesh_material, options: ToonDrawOptions { mesh_material: Some(mesh_material), receives_shadow: true, ..ToonDrawOptions::default() }, instance_layout, is_instanced: true, is_morphed, is_plain: false, has_vertex_color: false, probe_sphere: None });
		}
		let shader = mesh_material.get_shader();
		let table = self.read_mesh_shader_table(&shader);
		let material_base = mesh_material.get_material_base();
		let material_keyword_mask = table.read_draw_keyword_mask(mesh_material, self.get_color_space(), mesh_material.read_mesh_alpha_cutoff() > 0.0, false, is_draw_alpha_ignored(&ToonDrawOptions { mesh_material: Some(mesh_material), ..ToonDrawOptions::default() }), false);
		let (scene_keyword_mask, indirect_mode) = self.read_mesh_planned_scene(&shader, &table, material_base, material_keyword_mask, self.light_set.get_light_environment(), true, mesh_material.read_mesh_shadow_extinction() > 0.0, None);
		let Some(is_ambient_occlusion) = self.read_mesh_ambient_occlusion(gl, &shader, material_base, material_keyword_mask, scene_keyword_mask, self.ambient_occlusion_input.is_some()) else {
			return false;
		};
		let request = self.create_mesh_program_request(material_base, instance_layout, ShaderPass::Forward, is_morphed, false, false, is_ambient_occlusion, material_keyword_mask, scene_keyword_mask, indirect_mode);
		let key = self.ensure_mesh_program(gl, &shader, material_base, &request);
		matches!(self.mesh_program_table.get(&key), Some(Some(_)))
	}

	//==============================================================================
	/// 셰이더의 키워드 비트와 샘플러 유닛 표. (원본 readMeshShaderTable, 처음 볼 때 짓는다)
	//==============================================================================
	fn read_mesh_shader_table(&self, shader: &Shader) -> Rc<MeshShaderTable> {
		self.mesh_shader_table.borrow_mut().entry(shader.get_id()).or_insert_with(|| Rc::new(MeshShaderTable::new(shader))).clone()
	}

	//==============================================================================
	/// 셰이더를 든 재질의 그리기가 켜는 장면 낱말. (원본 readMeshSceneKeywordMask, 해 그림자와 거르기, 그림자 꿰뚫음 계수가 0 보다 큰 그리기인지, 점광과 그 그림자, 채움 빛, 안개)
	/// - 해 그림자는 그리기 꼴(receives_shadow)과 재질(get_receives_shadow)이 모두 받고 받을 그림자가 있을 때 켠다. 받지 않으면 점광 그림자도 끈다. (툰과 같은 뜻)
	//==============================================================================
	fn read_mesh_scene_keyword_mask(&self, table: &MeshShaderTable, material_base: &MaterialBase, light_environment: &LightEnvironment, is_shadow_received: bool, is_shadow_extinction: bool) -> u32 {
		let mut scene_keyword_mask = 0;
		let receives_shadow = is_shadow_received && material_base.get_receives_shadow();
		if let Some(shadow_input) = self.read_active_shadow_input().filter(|_| receives_shadow) {
			scene_keyword_mask |= self.read_mesh_shadow_keyword_mask(table);
			// 캐릭터 칸이 있는 판은 받는 몸이 모두 칸 자리로 읽는다. (툰과 같다)
			scene_keyword_mask |= if shadow_input.character_input.is_some() { table.character_shadow } else { 0 };
			scene_keyword_mask |= if is_shadow_extinction && self.is_shadow_extinction_enabled && !shadow_input.is_empty { table.shadow_extinction } else { 0 };
		}
		if light_environment.get_point_light_count() > 0 {
			scene_keyword_mask |= table.point_lights;
			scene_keyword_mask |= if table.point_lights != 0 && light_environment.is_point_light_listed() { POINT_LIGHT_LIST_KEYWORD_BIT } else { 0 };
			if receives_shadow && self.read_active_local_shadow_input().is_some() {
				scene_keyword_mask |= table.local_shadow;
			}
		}
		if light_environment.get_fill_light().1 != [0.0; 3] {
			scene_keyword_mask |= table.fill_light;
		}
		if light_environment.get_fog().is_some() && material_base.get_receives_fog() {
			scene_keyword_mask |= table.fog;
		}
		if light_environment.is_reflection_active() {
			scene_keyword_mask |= table.environment_reflection;
		}
		if self.is_ambient_occlusion_colored() {
			scene_keyword_mask |= table.ambient_occlusion_color;
		}
		scene_keyword_mask
	}

	//==============================================================================
	/// 셰이더를 든 재질의 그리기가 받는 바탕빛 길. (원본 readMeshIndirectMode, 재질이 반구로 정했으면 반구, 받을 라이트맵이 있으면(lightmap_mode) 그것, 장면 빛에 라이트 프로브가 있으면(has_light_probes) 그것, 아니면 장면 빛이 고른 길, 셰이더가 갖추지 않은 길은 반구)
	//==============================================================================
	fn read_mesh_indirect_mode(shader: &Shader, material_base: &MaterialBase, indirect_mode: IndirectMode, has_light_probes: bool, lightmap_mode: Option<IndirectMode>) -> IndirectMode {
		let indirect_source = material_base.get_receives_indirect();
		if indirect_source == IndirectSource::Hemisphere {
			return IndirectMode::Hemisphere;
		}
		if let Some(lightmap_mode) = lightmap_mode.filter(|lightmap_mode| matches!(indirect_source, IndirectSource::Auto | IndirectSource::Lightmap) && shader.read_indirect_mode(*lightmap_mode) == *lightmap_mode) {
			return lightmap_mode;
		}
		if has_light_probes && indirect_source != IndirectSource::Environment && shader.read_indirect_mode(IndirectMode::LightProbe) == IndirectMode::LightProbe {
			return IndirectMode::LightProbe;
		}
		shader.read_indirect_mode(indirect_mode)
	}

	//==============================================================================
	/// 라이트맵을 받는 그리기의 바탕빛 길. (방향을 읽는 품질이고 방향 텍스처가 있으면 방향 라이트맵)
	//==============================================================================
	fn read_lightmap_mode(light_environment: &LightEnvironment, lightmap: &Lightmap) -> IndirectMode {
		if light_environment.is_lightmap_directional() && lightmap.get_direction_texture().is_some() { IndirectMode::DirectionalLightmap } else { IndirectMode::Lightmap }
	}

	//==============================================================================
	/// 샘플러 한도를 넘으면 환경 반사와 방향 라이트맵과 반사 프로브 빼기. (원본 limitMeshReflection, 재질 텍스처와 켠 내장 샘플러를 더해 넘을 때, 환경 반사부터 빼고 바탕빛으로 대신한다)
	/// - 차례는 환경 반사, 방향 라이트맵(노멀 맵이 구운 빛에 걸리지 않는다), 반사 프로브다. 라이트맵의 색은 구운 직접 빛까지 담아서 빼지 않는다.
	//==============================================================================
	fn limit_mesh_reflection(shader: &Shader, table: &MeshShaderTable, material_base: &MaterialBase, material_keyword_mask: u32, scene_keyword_mask: u32) -> u32 {
		let is_within_limit = |scene_keyword_mask: u32| material_base.get_sampler_count() + shader.read_sampler_count(material_keyword_mask, scene_keyword_mask) <= SHADER_MAXIMUM_SAMPLERS;
		if scene_keyword_mask & (table.environment_reflection | table.lightmap_direction | table.reflection_probe) == 0 || is_within_limit(scene_keyword_mask) {
			return scene_keyword_mask;
		}
		let mut scene_keyword_mask = scene_keyword_mask & !table.environment_reflection;
		if !is_within_limit(scene_keyword_mask) {
			scene_keyword_mask &= !table.lightmap_direction;
		}
		if scene_keyword_mask & table.reflection_probe == 0 || is_within_limit(scene_keyword_mask) {
			return scene_keyword_mask;
		}
		scene_keyword_mask & !(table.reflection_probe | table.reflection_probe_blending | table.reflection_probe_box_projection)
	}

	//==============================================================================
	/// 물체가 비출 반사 프로브를 골라 장면 낱말에 넣기. (원본 addReflectionProbeKeywords)
	/// - 섞지 않는 품질이면 프로브 하나만 비추므로 환경 반사를 뺀다. (샘플러와 변형을 아낀다)
	/// - 닿는 프로브가 없으면 환경만 받는 몸 그대로다. 환경맵이 없는 장면은 구역 안팎의 셈이 이어지게 몫이 0 인 채로 넣는다.
	//==============================================================================
	fn add_reflection_probe_keywords(table: &MeshShaderTable, light_environment: &LightEnvironment, reflection_probes: &ReflectionProbeGroup, sphere: &[f64; 4], scene_keyword_mask: u32) -> (u32, ReflectionProbeSelection) {
		let is_blending = light_environment.is_reflection_probe_blending();
		let selection = reflection_probes.select_probes(sphere, is_blending);
		if selection.first.is_none() && (!is_blending || light_environment.has_environment_harmonics()) {
			return (scene_keyword_mask, selection);
		}
		let mut mask = scene_keyword_mask | table.reflection_probe;
		if is_blending {
			mask |= table.reflection_probe_blending;
		}
		else {
			mask &= !table.environment_reflection;
		}
		if light_environment.is_reflection_probe_box_projection() {
			mask |= table.reflection_probe_box_projection;
		}
		(mask, selection)
	}

	//==============================================================================
	/// 반사 프로브를 건 장면에서 프로브를 비출 때의 장면 낱말. (찍기 전이면 찍은 뒤의 것으로 본다, 프로브가 없거나 반사를 껐으면 None, 미리 짓기와 셰이더 적기가 쓴다)
	//==============================================================================
	fn read_probe_lit_mask(shader: &Shader, table: &MeshShaderTable, material_base: &MaterialBase, material_keyword_mask: u32, light_environment: &LightEnvironment, scene_keyword_mask: u32) -> Option<u32> {
		if table.reflection_probe == 0 || light_environment.get_reflection_probes().is_none() || !light_environment.is_reflection_enabled() {
			return None;
		}
		let is_blending = light_environment.is_reflection_probe_blending();
		let probe_mask = table.reflection_probe | if is_blending { table.reflection_probe_blending } else { 0 } | if light_environment.is_reflection_probe_box_projection() { table.reflection_probe_box_projection } else { 0 };
		let base_mask = if is_blending { scene_keyword_mask } else { scene_keyword_mask & !table.environment_reflection };
		Some(ToonRenderer::limit_mesh_reflection(shader, table, material_base, material_keyword_mask, base_mask | probe_mask))
	}

	//==============================================================================
	/// 고른 반사 프로브의 값과 배열 텍스처 올리기. (원본 uploadReflectionProbes, 앞서 올린 것과 같은 프로브, 같은 판, 같은 렌더 원점이면 값은 건너뛴다)
	//==============================================================================
	fn upload_reflection_probes(&self, gl: &crate::GlContext, entry: &MeshProgramEntry, light_environment: &LightEnvironment, selection: &ReflectionProbeSelection) {
		let Some(reflection_probes) = light_environment.get_reflection_probes() else {
			return;
		};
		let render_origin = self.renderer.get_render_origin();
		let intensity = light_environment.get_reflection_intensity();
		let reflection_probe_key = Some((selection.read_version_key(), render_origin, intensity));
		if entry.reflection_probe_key.get() != reflection_probe_key {
			entry.reflection_probe_key.set(reflection_probe_key);
			unsafe {
				gl.uniform_4_f32_slice(entry.program.get_uniform_location(gl, REFLECTION_PROBE_VALUES_NAME).as_ref(), &reflection_probes.read_selection_values(selection, render_origin, intensity));
			}
		}
		if self.bound_reflection_probe_texture.get() != reflection_probes.get_texture() {
			self.bound_reflection_probe_texture.set(reflection_probes.get_texture());
			Renderer3D::apply_active_texture(gl, glow::TEXTURE0 + REFLECTION_PROBE_TEXTURE_UNIT);
			unsafe {
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D_ARRAY, reflection_probes.get_texture());
			}
		}
	}

	//==============================================================================
	/// 물체 자리의 라이트 프로브 올리기. (원본 uploadLightProbes, sphere 는 물체의 월드 경계 구, 그리기마다)
	//==============================================================================
	fn upload_light_probes(gl: &crate::GlContext, program: &ShaderProgram, light_set: &ToonLightSet, sphere: &[f64; 4]) {
		let light_environment = light_set.get_light_environment();
		let Some(light_probes) = light_environment.get_light_probes() else {
			return;
		};
		let hemisphere_scale = if light_set.get_light_response().get_light_model().is_energy_normalized { 1.0 / std::f64::consts::PI } else { 1.0 };
		let mut values = light_probes.read_irradiance_vectors([sphere[0], sphere[1], sphere[2]], &light_environment.read_base_irradiance_vectors(hemisphere_scale));
		values[3] = light_environment.get_reflection_intensity() as f32;
		unsafe {
			gl.uniform_4_f32_slice(program.get_uniform_location(gl, LIGHT_PROBE_VALUES_NAME).as_ref(), &values);
		}
	}

	//==============================================================================
	/// 라이트맵이나 라이트 프로브를 받는 그리기인지. (라이트맵은 물체마다 아틀라스 안 자리가, 프로브는 자리마다 빛이 달라 자동 인스턴싱으로 묶지 않는다, 묶으려면 재질의 IndirectSource 를 Environment 로)
	//==============================================================================
	pub(crate) fn is_light_probe_draw(&self, options: &ToonDrawOptions) -> bool {
		let light_set = options.light_set.unwrap_or(&self.light_set);
		if !self.renderer.is_shadow_pass && light_set.get_light_environment().read_lightmap(options.lightmap_index).is_some() {
			let is_received = options.mesh_material.map_or(light_set.get_light_response().is_lightmap_diffuse(), |mesh_material| ToonRenderer::read_mesh_indirect_mode(&mesh_material.get_shader(), mesh_material.get_material_base(), IndirectMode::Hemisphere, false, Some(IndirectMode::Lightmap)) == IndirectMode::Lightmap);
			if is_received {
				return true;
			}
		}
		if self.renderer.is_shadow_pass || light_set.get_light_environment().read_active_light_probes().is_none() {
			return false;
		}
		options.mesh_material.map_or(light_set.get_light_response().is_light_probe_diffuse(), |mesh_material| ToonRenderer::read_mesh_indirect_mode(&mesh_material.get_shader(), mesh_material.get_material_base(), IndirectMode::Hemisphere, true, None) == IndirectMode::LightProbe)
	}

	//==============================================================================
	/// 그리기의 라이트맵 올리기. (원본 uploadLightmap, 텍스처를 묶고 아틀라스 안 자리와 설정을 올린다)
	//==============================================================================
	fn upload_lightmap(&self, gl: &crate::GlContext, program: &ShaderProgram, lightmap: &Lightmap, scale_offset: [f64; 4], reflection_intensity: f64, is_directional: bool) {
		self.write_uniform_floats(gl, program, LIGHTMAP_SCALE_OFFSET_NAME, 4, scale_offset);
		self.write_uniform_floats(gl, program, LIGHTMAP_SETTINGS_NAME, 2, [lightmap.get_rgbm_range(), reflection_intensity, 0.0, 0.0]);
		self.write_uniform_1i(gl, program, LIGHTMAP_SAMPLER_NAME, LIGHTMAP_TEXTURE_UNIT as i32);
		ToonRenderer::bind_texture_2d(gl, LIGHTMAP_TEXTURE_UNIT, lightmap.get_color_texture());
		if let Some(direction_texture) = lightmap.get_direction_texture().filter(|_| is_directional) {
			self.write_uniform_1i(gl, program, LIGHTMAP_DIRECTION_SAMPLER_NAME, LIGHTMAP_DIRECTION_TEXTURE_UNIT as i32);
			ToonRenderer::bind_texture_2d(gl, LIGHTMAP_DIRECTION_TEXTURE_UNIT, direction_texture);
		}
	}

	//==============================================================================
	/// 툰 몸의 샘플러가 한도를 넘으면 라이트맵 갈래 빼기. (원본 limitLightmapFeatures, 방향 라이트맵부터, 그래도 넘으면 라이트맵을 빼고 하늘과 땅 반구와 실시간 빛으로 그린다)
	//==============================================================================
	fn limit_lightmap_features(material: Option<&ToonMaterial>, feature_mask: u32, light_feature_mask: u32) -> u32 {
		let is_within_limit = |light_feature_mask: u32| read_material_sampler_count(material) + read_builtin_sampler_count(feature_mask, light_feature_mask) <= SHADER_MAXIMUM_SAMPLERS;
		if light_feature_mask & TOON_LIGHT_FEATURE_LIGHTMAP_DIFFUSE == 0 || is_within_limit(light_feature_mask) {
			return light_feature_mask;
		}
		let light_feature_mask = light_feature_mask & !TOON_LIGHT_FEATURE_LIGHTMAP_DIRECTION;
		if is_within_limit(light_feature_mask) { light_feature_mask } else { light_feature_mask & !TOON_LIGHT_FEATURE_LIGHTMAP_DIFFUSE }
	}

	//==============================================================================
	/// 구운 것을 받는 그리기의 장면 낱말. (원본 applyBakedKeywords, 라이트맵 갈래를 켜고, 직접까지 구운 빛의 갈래를 끈다)
	/// - 구운 해는 그림자도 구웠으니 해 그림자 갈래를 뺀다. 구운 채움 빛은 채움 빛 갈래를, 점광이 모두 구운 것이면 점광 갈래를 뺀다. (빠진 만큼 셈과 샘플러가 준다)
	//==============================================================================
	fn apply_baked_keywords(table: &MeshShaderTable, light_environment: &LightEnvironment, scene_keyword_mask: u32, indirect_mode: IndirectMode, baked_light_mask: u32) -> u32 {
		let mut mask = scene_keyword_mask;
		if matches!(indirect_mode, IndirectMode::Lightmap | IndirectMode::DirectionalLightmap) {
			mask |= table.lightmap;
			mask |= if indirect_mode == IndirectMode::DirectionalLightmap { table.lightmap_direction } else { 0 };
			mask |= if light_environment.is_lightmap_bicubic() { table.lightmap_bicubic } else { 0 };
		}
		if baked_light_mask == 0 {
			return mask;
		}
		if baked_light_mask & BAKED_SUN_BIT != 0 {
			mask &= !(table.shadow | table.soft_shadow | table.shadow_compare | table.character_shadow);
		}
		if baked_light_mask & BAKED_FILL_BIT != 0 {
			mask &= !table.fill_light;
		}
		let point_light_bits = (1u32 << light_environment.get_point_light_count()) - 1;
		if baked_light_mask & point_light_bits == point_light_bits {
			mask &= !(table.point_lights | table.local_shadow | POINT_LIGHT_LIST_KEYWORD_BIT);
		}
		mask
	}

	//==============================================================================
	/// 자동 인스턴싱의 프로브 열쇠. (원본 readProbeBatchKey, 같은 열쇠끼리만 한 번에 그린다, 프로브를 받지 않는 그리기는 None)
	//==============================================================================
	pub(crate) fn read_probe_batch_key(&self, mesh: &ToonMesh, model_matrix: &Matrix4, options: &ToonDrawOptions) -> Option<(u64, u64)> {
		let mesh_material = options.mesh_material.filter(|_| !self.renderer.is_shadow_pass)?;
		let light_environment = options.light_set.unwrap_or(&self.light_set).get_light_environment();
		let reflection_probes = light_environment.read_active_reflection_probes()?;
		if self.read_mesh_shader_table(&mesh_material.get_shader()).reflection_probe == 0 {
			return None;
		}
		let shifted_matrix = self.renderer.read_shifted_model_matrix(model_matrix, options.world_offset);
		let sphere = self.renderer.read_draw_sphere(DrawBounds::Model, mesh, &shifted_matrix, 0, None, &[], TOON_INSTANCE_FLOAT_COUNT, None, options.probe_anchor);
		Some(reflection_probes.select_probes(&sphere, light_environment.is_reflection_probe_blending()).read_batch_key())
	}

	//==============================================================================
	/// 미리 지을 몸의 장면 낱말과 바탕빛 길. (원본 readMeshPlannedScene, 기본 장면 빛의 환경맵은 첫 프레임을 시작할 때 지어지므로 다 지어진 뒤의 것으로 본다)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn read_mesh_planned_scene(&self, shader: &Shader, table: &MeshShaderTable, material_base: &MaterialBase, material_keyword_mask: u32, light_environment: &LightEnvironment, is_shadow_received: bool, is_shadow_extinction: bool, lightmap: Option<&Lightmap>) -> (u32, IndirectMode) {
		let is_environment_planned = light_environment.get_id() == self.light_set.get_light_environment().get_id();
		self.read_mesh_built_scene(shader, table, material_base, material_keyword_mask, light_environment, is_shadow_received, is_shadow_extinction, lightmap, is_environment_planned)
	}

	//==============================================================================
	/// 미리 지을 몸의 장면 낱말과 바탕빛 길의 셈. (is_environment_planned 면 장면 빛의 환경맵을 다 지어진 것으로 본다)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn read_mesh_built_scene(&self, shader: &Shader, table: &MeshShaderTable, material_base: &MaterialBase, material_keyword_mask: u32, light_environment: &LightEnvironment, is_shadow_received: bool, is_shadow_extinction: bool, lightmap: Option<&Lightmap>, is_environment_planned: bool) -> (u32, IndirectMode) {
		let mut scene_keyword_mask = self.read_mesh_scene_keyword_mask(table, material_base, light_environment, is_shadow_received, is_shadow_extinction);
		let mut indirect_mode = light_environment.read_active_indirect_mode();
		if is_environment_planned && light_environment.get_environment_map().is_some() {
			light_environment.follow_quality_settings();
			if light_environment.is_reflection_enabled() {
				scene_keyword_mask |= table.environment_reflection;
			}
			indirect_mode = light_environment.get_indirect_mode();
		}
		let lightmap_mode = lightmap.map(|lightmap| ToonRenderer::read_lightmap_mode(light_environment, lightmap));
		let indirect_mode = ToonRenderer::read_mesh_indirect_mode(shader, material_base, indirect_mode, light_environment.get_light_probes().is_some(), lightmap_mode);
		if matches!(indirect_mode, IndirectMode::Lightmap | IndirectMode::DirectionalLightmap) {
			let scene_keyword_mask = ToonRenderer::apply_baked_keywords(table, light_environment, scene_keyword_mask, indirect_mode, light_environment.read_baked_light_mask());
			let scene_keyword_mask = ToonRenderer::limit_mesh_reflection(shader, table, material_base, material_keyword_mask, scene_keyword_mask);
			return (scene_keyword_mask, if scene_keyword_mask & table.lightmap_direction != 0 { IndirectMode::DirectionalLightmap } else { IndirectMode::Lightmap });
		}
		(ToonRenderer::limit_mesh_reflection(shader, table, material_base, material_keyword_mask, scene_keyword_mask), indirect_mode)
	}

	//==============================================================================
	/// 해 그림자를 받을 때의 장면 키워드. (받기와 지금 거르기의 두 비트)
	//==============================================================================
	fn read_mesh_shadow_keyword_mask(&self, table: &MeshShaderTable) -> u32 {
		let is_pcss = matches!(self.shadow_filter, ShadowFilter::Pcss16 | ShadowFilter::Pcss32);
		table.shadow | if self.shadow_filter != ShadowFilter::Hard { table.soft_shadow } else { 0 } | if is_pcss { 0 } else { table.shadow_compare }
	}

	//==============================================================================
	/// 셰이더를 든 재질의 프로그램 요청 짓기. (원본 createMeshProgramRequest, 조각이 없는 재질은 재질을 빼 같은 키워드의 재질끼리 프로그램을 같이 쓴다)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn create_mesh_program_request<'r>(&self, material_base: &'r MaterialBase, instance_layout: Option<&'r ToonInstanceLayout>, pass: ShaderPass, is_morphed: bool, is_lod_faded: bool, is_alpha_tested: bool, is_ambient_occlusion: bool, material_keyword_mask: u32, scene_keyword_mask: u32, indirect_mode: IndirectMode) -> ShaderProgramRequest<'r> {
		let has_body_chunk = !material_base.get_uniform_chunk().is_empty() || !material_base.get_surface_chunk().is_empty() || !material_base.get_light_chunk().is_empty();
		let has_chunk = !material_base.get_vertex_chunk().is_empty() || (pass != ShaderPass::ShadowCaster && has_body_chunk);
		ShaderProgramRequest { pass: Some(pass), material: if has_chunk { Some(material_base) } else { None }, instance_layout, material_keyword_mask: Some(material_keyword_mask), scene_keyword_mask: Some(scene_keyword_mask), indirect_mode, is_morphed, is_lod_faded, is_ambient_occlusion, is_alpha_tested, color_space: Some(self.renderer.color_space), ..ShaderProgramRequest::default() }
	}

	//==============================================================================
	/// 셰이더를 든 재질의 이름. (알림 글, 이름이 없으면 번호)
	//==============================================================================
	fn read_mesh_material_name(material_base: &MaterialBase) -> String {
		if material_base.get_name().is_empty() { material_base.get_id().to_string() } else { String::from(material_base.get_name()) }
	}

	//==============================================================================
	/// 셰이더를 든 재질의 프로그램이 있게 하기. (원본 readMeshProgramEntry, 없으면 그 자리에서 짓는다, 미리 짓기가 맡긴 것이 있으면 그것을 끝낸다, 짓지 못한 것은 알리고 None 을 기억한다)
	//==============================================================================
	fn ensure_mesh_program(&mut self, gl: &crate::GlContext, shader: &Shader, material_base: &MaterialBase, request: &ShaderProgramRequest) -> ShaderProgramKey {
		let key = ShaderProgramCache::read_program_key(shader, request);
		if self.mesh_program_table.contains_key(&key) {
			return key;
		}
		if !self.unlisted_program_keys.contains(&key) {
			if self.program_cache.has_pending_build(&key) {
				self.finish_mesh_program(gl, key);
			}
			else {
				let started = ShaderProgramCache::start_program(gl, shader, request, false);
				self.insert_mesh_program(gl, key, &ToonRenderer::read_mesh_material_name(material_base), started);
			}
		}
		if self.unlisted_program_keys.contains(&key) {
			// 점광 번호 목록을 넣어 짓지 못한 기기는 보통 몸으로 그린다. (고른 점광 여덟을 유니폼에 모아 올린다)
			return self.ensure_mesh_program(gl, shader, material_base, &ShaderProgramRequest { scene_keyword_mask: request.scene_keyword_mask.map(|scene_keyword_mask| scene_keyword_mask & !POINT_LIGHT_LIST_KEYWORD_BIT), ..*request });
		}
		key
	}

	//==============================================================================
	/// 미리 짓기가 맡긴 프로그램 끝내기. (아직 짓는 중이면 기다린다)
	//==============================================================================
	fn finish_mesh_program(&mut self, gl: &crate::GlContext, key: ShaderProgramKey) {
		let taken_build = self.program_cache.take_pending_build(&key);
		if let Some(pending_build) = taken_build {
			if let Some(program) = pending_build.program_list.into_iter().next() {
				self.insert_mesh_program(gl, key, &pending_build.name, Ok(program));
			}
		}
	}

	//==============================================================================
	/// 지은 프로그램을 칸에 넣기. (샘플러 유닛과 블록 자리를 정한다, 짓지 못했으면 한 번 알리고 None)
	//==============================================================================
	fn insert_mesh_program(&mut self, gl: &crate::GlContext, key: ShaderProgramKey, name: &str, started: Result<ShaderProgram, String>) {
		let finished = started.and_then(|program| {
			program.finish_build(gl)?;
			Ok(program)
		});
		let entry = match finished {
			Ok(program) => {
				unsafe {
					let previous_program = crate::graphics3d::read_program_binding(gl);
					program.use_program(gl);
					let table = self.mesh_shader_table.borrow().get(&key.shader_id).cloned();
					for (sampler_name, unit) in table.iter().flat_map(|table| table.sampler_unit_list.iter()) {
						if let Some(sampler_location) = program.get_uniform_location(gl, sampler_name) {
							gl.uniform_1_i32(Some(&sampler_location), *unit as i32);
						}
					}
					if let Some(sampler_location) = program.get_uniform_location(gl, HAIR_DEPTH_SAMPLER_NAME) {
						gl.uniform_1_i32(Some(&sampler_location), HAIR_DEPTH_TEXTURE_UNIT as i32);
					}
					ToonRenderer::bind_frame_block(gl, &program);
					ToonRenderer::bind_uniform_block(gl, &program, MESH_MATERIAL_BLOCK_NAME, MATERIAL_BLOCK_BINDING);
					crate::core::glstatecache::use_program(gl, previous_program);
				}
				Some(MeshProgramEntry { light_environment_id: Cell::new(0), light_version: Cell::new(u64::MAX), light_origin: Cell::new([0.0; 3]), is_energy_normalized: Cell::new(false), light_baked_mask: Cell::new(0), point_light_state: PointLightProgramState::new(key.scene_keyword_mask & POINT_LIGHT_LIST_KEYWORD_BIT != 0 && pointlightlist::bind_program_blocks(gl, &program)), reflection_probe_key: Cell::new(None), program })
			}
			Err(error) if key.scene_keyword_mask & POINT_LIGHT_LIST_KEYWORD_BIT != 0 && !gl.is_context_lost() => {
				eprintln!("[ToonRenderer] 재질 {} 의 점광 번호 목록 셰이더를 짓지 못해 보통 셰이더로 그린다. {}", name, error);
				self.unlisted_program_keys.insert(key);
				return;
			}
			Err(error) => {
				eprintln!("[ToonRenderer] 재질 {} 의 셰이더를 짓지 못해 그리기를 건너뛴다. {}", name, error);
				// 컨텍스트를 잃은 탓이면 기억하지 않고 되살린 뒤 다시 짓는다.
				if !crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}", name), &error) {
					return;
				}
				None
			}
		};
		self.mesh_program_table.insert(key, entry);
	}

	//==============================================================================
	/// 셰이더를 든 재질의 몸 샘플러 한도 보기. (원본 readMeshAmbientOcclusion, 재질 텍스처와 켠 내장 샘플러를 더해 SHADER_MAXIMUM_SAMPLERS 를 넘으면 모서리 어둠을 먼저 빼고, 그래도 넘으면 None, 한 번 알린다)
	//==============================================================================
	fn read_mesh_ambient_occlusion(&self, gl: &crate::GlContext, shader: &Shader, material_base: &MaterialBase, material_keyword_mask: u32, scene_keyword_mask: u32, is_ambient_occlusion: bool) -> Option<bool> {
		let limited_ambient_occlusion = ToonRenderer::limit_mesh_ambient_occlusion(shader, material_base, material_keyword_mask, scene_keyword_mask, is_ambient_occlusion);
		if limited_ambient_occlusion == Some(is_ambient_occlusion) {
			return limited_ambient_occlusion;
		}
		let is_drawn = limited_ambient_occlusion.is_some();
		let key = ShaderProgramKey { material_id: material_base.get_id(), instance_layout_id: 0, shader_id: shader.get_id(), pass: Some(ShaderPass::Forward), is_ambient_occlusion: is_drawn, is_morphed: false, is_lod_faded: false, is_alpha_tested: false, material_keyword_mask: Some(material_keyword_mask), scene_keyword_mask, indirect_mode: crate::graphics3d::shader::IndirectMode::Hemisphere };
		if !self.program_cache.is_sampler_limit_reported(&key) {
			let name = ToonRenderer::read_mesh_material_name(material_base);
			let result = if is_drawn { "모서리 어둠 없이 그린다" } else { "그리기를 건너뛴다" };
			let error = format!("ToonRenderer: 재질 {} 의 조각 셰이더 샘플러가 한도 {} 개를 넘어 {}. (재질 조각 {} 개, 내장 {})", name, SHADER_MAXIMUM_SAMPLERS, result, material_base.get_sampler_count(), shader.read_sampler_name_list(material_keyword_mask, scene_keyword_mask).join(", "));
			eprintln!("[ToonRenderer] {}", error);
			if crate::core::shaderprogram::report_shader_build_failure(gl, &format!("ToonRenderer.{}", name), &error) {
				self.program_cache.add_sampler_limit_report(key);
			}
		}
		limited_ambient_occlusion
	}

	//==============================================================================
	/// 샘플러 한도 안에서 모서리 어둠을 받을지. (넘으면 모서리 어둠을 먼저 빼고, 그래도 넘으면 None, 알리지는 않는다)
	//==============================================================================
	fn limit_mesh_ambient_occlusion(shader: &Shader, material_base: &MaterialBase, material_keyword_mask: u32, scene_keyword_mask: u32, is_ambient_occlusion: bool) -> Option<bool> {
		let sampler_count = material_base.get_sampler_count() + shader.read_sampler_count(material_keyword_mask, scene_keyword_mask);
		if sampler_count > SHADER_MAXIMUM_SAMPLERS {
			return None;
		}
		Some(is_ambient_occlusion && sampler_count < SHADER_MAXIMUM_SAMPLERS)
	}

	//==============================================================================
	/// 셰이더를 든 재질의 텍스처 묶기. (원본 bindMeshTextures, 셰이더의 샘플러는 정한 유닛에, 그 밖의 이름과 그리기 꼴의 textures 는 빈 유닛에 차례로 묶고 유닛을 넣는다)
	//==============================================================================
	fn bind_mesh_textures(&self, gl: &crate::GlContext, program: &ShaderProgram, table: &MeshShaderTable, mesh_material: &dyn MeshMaterial, textures: &[(&str, GlTexture)]) {
		let mut free_unit = FIRST_MATERIAL_TEXTURE_UNIT;
		let last_unit = FIRST_MATERIAL_TEXTURE_UNIT + TOON_MAXIMUM_MATERIAL_TEXTURES as u32;
		for (uniform_name, texture) in mesh_material.read_mesh_texture_list() {
			match table.sampler_unit_list.iter().find(|(sampler_name, _)| *sampler_name == uniform_name) {
				Some((_, sampler_unit)) => {
					self.bind_texture_unit(gl, *sampler_unit, texture);
				}
				None => {
					if free_unit < last_unit {
						self.bind_texture_unit(gl, free_unit, texture);
						self.write_uniform_1i(gl, program, &uniform_name, free_unit as i32);
						free_unit += 1;
					}
				}
			}
		}
		for (uniform_name, texture) in textures {
			if free_unit < last_unit {
				self.bind_texture_unit(gl, free_unit, Some(*texture));
				self.write_uniform_1i(gl, program, uniform_name, free_unit as i32);
				free_unit += 1;
			}
		}
	}

	//==============================================================================
	/// 그리기 꼴의 렌더 상태 걸기. (원본 applyDrawStateRenderState, 스텐실, 깊이 비교, 깊이 쓰기, Renderer3D::apply_draw_render_state)
	/// - 프로브를 찍는 판에는 스텐실이 없어 스텐실을 걸지 않는다. 뒷면만 그리는 프로브 패스는 깊이 비교도 그 패스의 것(LESS) 그대로 둔다.
	//==============================================================================
	fn apply_options_render_state(&self, gl: &crate::GlContext, options: &ToonDrawOptions) -> AppliedDrawRenderState {
		let stencil_state = if self.capture_state.is_some() { None } else { read_draw_stencil_state(options) };
		let depth_compare = if self.is_backface_capture { CompareFunction::LessEqual } else { read_draw_depth_compare(options) };
		self.renderer.apply_draw_render_state(gl, stencil_state, depth_compare, options.depth_write)
	}

	//==============================================================================
	/// 그리기 하나의 면 버리기 걸기와 풀기. (원본 applyDrawCullMode, releaseDrawCullMode, 그리기 앞뒤에 한 번씩, 풀면 프레임의 그리기 상태인 Back)
	/// - 부르는 쪽의 상태로 그리는 패스(begin_direct_pass)는 걸지 않는다. (면 버리기는 부르는 쪽 것이다)
	//==============================================================================
	fn apply_draw_cull_mode(&self, gl: &crate::GlContext, cull_mode: CullMode, is_released: bool) {
		if self.direct_pass.is_some() {
			return;
		}
		if cull_mode == CullMode::Off {
			unsafe {
				if is_released {
					crate::core::glstatecache::enable(gl, glow::CULL_FACE);
				}
				else {
					crate::core::glstatecache::disable(gl, glow::CULL_FACE);
				}
			}
		}
		if is_released || cull_mode != CullMode::Off {
			self.apply_cull_face(gl, if !is_released && cull_mode == CullMode::Front { glow::FRONT } else { glow::BACK });
		}
	}

	//==============================================================================
	/// 셰이더를 든 재질 프로그램의 장면 빛 올리기. (원본 uploadMeshLightUniforms, 같은 장면 빛, 같은 판, 같은 렌더 원점, 같은 빛 꼴이면 건너뛴다)
	//==============================================================================
	fn upload_mesh_light_uniforms(&self, gl: &crate::GlContext, entry: &MeshProgramEntry, light_set: &ToonLightSet, baked_light_mask: u32) {
		let light_environment = light_set.get_light_environment();
		let render_origin = self.renderer.get_render_origin();
		let is_energy_normalized = light_set.get_light_response().get_light_model().is_energy_normalized;
		if entry.light_environment_id.get() == light_environment.get_id() && entry.light_version.get() == light_environment.get_version() && entry.light_origin.get() == render_origin && entry.is_energy_normalized.get() == is_energy_normalized && entry.light_baked_mask.get() == baked_light_mask {
			return;
		}
		entry.light_environment_id.set(light_environment.get_id());
		entry.light_version.set(light_environment.get_version());
		entry.light_origin.set(render_origin);
		entry.is_energy_normalized.set(is_energy_normalized);
		entry.light_baked_mask.set(baked_light_mask);
		entry.point_light_state.placed_serial.set(None); // 여덟 칸 유니폼을 장면의 앞 점광으로 다시 쓴다. (apply_draw_point_lights 가 다시 놓는다)
		let program = &entry.program;
		upload_light_environment(gl, program, light_environment, render_origin, 0);
		clear_baked_light_uniforms(gl, program, baked_light_mask);
		unsafe {
			gl.uniform_1_f64(program.get_uniform_location(gl, "energyNormalized").as_ref(), if is_energy_normalized { 1.0 } else { 0.0 });
			if let Some(sun_radiance_location) = program.get_uniform_location(gl, "sunRadiance") {
				// 옛 겉모습의 꼴 없는 그리기만 읽는다. (f32 로 먼저 줄인 색에 π 를 곱한다)
				let sun_color = if baked_light_mask & BAKED_SUN_BIT != 0 { [0.0; 3] } else { light_environment.get_sun_color() };
				gl.uniform_3_f32(Some(&sun_radiance_location), sun_color[0] as f32 * LIGHT_COLOR_SCALE, sun_color[1] as f32 * LIGHT_COLOR_SCALE, sun_color[2] as f32 * LIGHT_COLOR_SCALE);
			}
			if let Some(fog) = light_environment.get_fog() {
				gl.uniform_3_f64(program.get_uniform_location(gl, "fogColor").as_ref(), fog.color[0], fog.color[1], fog.color[2]);
				gl.uniform_2_f64(program.get_uniform_location(gl, "fogRange").as_ref(), fog.start_distance, fog.end_distance);
			}
		}
	}

	//==============================================================================
	/// 프로브를 고를 물체의 월드 경계 구. (부르는 쪽의 상태로 그리는 패스가 정했으면 그것)
	//==============================================================================
	fn read_mesh_probe_sphere(&self, draw_bounds: DrawBounds, mesh: &ToonMesh, model_matrix: &Matrix4, instance_count: i32, instance_buffer: Option<&ToonInstanceBuffer>, options: &ToonDrawOptions) -> [f64; 4] {
		if let Some(direct_probe_sphere) = self.direct_pass.and_then(|direct_pass| direct_pass.probe_sphere) {
			return direct_probe_sphere;
		}
		let batch_data = self.batch_data.borrow();
		let instance_data: &[f32] = if draw_bounds == DrawBounds::BatchData { &batch_data } else { &self.instance_data };
		self.renderer.read_draw_sphere(draw_bounds, mesh, model_matrix, instance_count, instance_buffer, instance_data, TOON_INSTANCE_FLOAT_COUNT, self.instance_buffer_shift, options.probe_anchor)
	}

	//==============================================================================
	/// 셰이더를 든 재질의 몸 하나가 쓸 장면 낱말과 바탕빛 길과 프로브. (지금 받는 그림자와 빛과 품질로, 그리기와 셰이더 적기가 같이 쓴다)
	///
	/// # 인자
	/// - `shader`, `table`: 재질의 셰이더와 그 표.
	/// - `material_base`: 재질.
	/// - `material_keyword_mask`: 재질 낱말.
	/// - `options`: 그리기 꼴.
	/// - `is_plain`: 옛 겉모습의 꼴 없는 그리기인지.
	/// - `is_instanced`: 인스턴스로 그리는지. (라이트맵을 받지 않는다)
	/// - `read_sphere`: 물체의 월드 경계 구. (프로브를 고를 때만 부른다)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn read_mesh_body_plan(&self, shader: &Shader, table: &MeshShaderTable, material_base: &MaterialBase, material_keyword_mask: u32, options: &ToonDrawOptions, is_plain: bool, is_instanced: bool, read_sphere: &dyn Fn() -> [f64; 4]) -> MeshBodyPlan {
		let light_environment = options.light_set.unwrap_or(&self.light_set).get_light_environment();
		let mut scene_keyword_mask = self.read_mesh_scene_keyword_mask(table, material_base, light_environment, options.receives_shadow, read_shadow_extinction(options) > 0.0) | if is_plain { table.plain_draw } else { 0 };
		let lightmap_mode = light_environment.read_lightmap(options.lightmap_index).filter(|_| !is_instanced).map(|lightmap| ToonRenderer::read_lightmap_mode(light_environment, lightmap));
		let mut indirect_mode = ToonRenderer::read_mesh_indirect_mode(shader, material_base, light_environment.read_active_indirect_mode(), light_environment.read_active_light_probes().is_some(), lightmap_mode);
		let is_lightmap = matches!(indirect_mode, IndirectMode::Lightmap | IndirectMode::DirectionalLightmap);
		let mut baked_light_mask = 0;
		if is_lightmap || (indirect_mode == IndirectMode::LightProbe && light_environment.get_light_probes().is_some_and(|light_probes| light_probes.has_baked_lights())) {
			baked_light_mask = light_environment.read_baked_light_mask();
		}
		scene_keyword_mask = ToonRenderer::apply_baked_keywords(table, light_environment, scene_keyword_mask, indirect_mode, baked_light_mask);
		let reflection_probes = light_environment.read_active_reflection_probes().filter(|_| table.reflection_probe != 0);
		let probe_sphere = if reflection_probes.is_some() || indirect_mode == IndirectMode::LightProbe { read_sphere() } else { [0.0; 4] };
		let mut probe_selection = ReflectionProbeSelection::default();
		if let Some(reflection_probes) = reflection_probes {
			(scene_keyword_mask, probe_selection) = ToonRenderer::add_reflection_probe_keywords(table, light_environment, reflection_probes, &probe_sphere, scene_keyword_mask);
		}
		scene_keyword_mask = ToonRenderer::limit_mesh_reflection(shader, table, material_base, material_keyword_mask, scene_keyword_mask);
		if self.is_reflection_share_written {
			scene_keyword_mask |= table.reflection_share;
		}
		if indirect_mode == IndirectMode::DirectionalLightmap && scene_keyword_mask & table.lightmap_direction == 0 {
			indirect_mode = IndirectMode::Lightmap;
		}
		MeshBodyPlan { scene_keyword_mask, indirect_mode, probe_selection, probe_sphere, baked_light_mask }
	}

	//==============================================================================
	/// 셰이더를 든 재질의 그리기 본체. (원본 drawWithCount 의 재질 셰이더 갈래와 drawMeshMaterialBody, 그림자 패스면 깊이만, 바깥선 껍데기는 없다)
	/// - 빛은 그리기의 빛 묶음(없으면 기본)의 장면 빛이다. 툰 빛 반응은 빛 꼴(÷π)만 읽어 같은 빛에서 툰과 밝기 단위를 맞춘다.
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn draw_mesh_material_with_count(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, model_matrix: &Matrix4, instance_count: i32, options: &ToonDrawOptions, mesh_material: &dyn MeshMaterial, instance_buffer: Option<&ToonInstanceBuffer>, parts: u32, batch_vertex_arrays: Option<(GlVertexArray, Option<GlVertexArray>)>) {
		let draw_bounds = self.draw_bounds;
		self.draw_bounds = DrawBounds::Unknown;
		if parts & DRAW_PART_BODY == 0 || (!options.is_body_drawn && !self.renderer.is_shadow_pass) || (self.is_backface_capture && is_transparent_draw(options)) {
			return;
		}
		let instance_layout = instance_buffer.map(|instance_buffer| &instance_buffer.layout);
		let morph_weights = read_active_morph_weights(mesh, options.morph_weights);
		let lod_fade = read_lod_fade(options.lod_fade);
		let is_lod_faded = lod_fade < 1.0;
		let material_base = mesh_material.get_material_base();
		let shader = mesh_material.get_shader();
		let table = self.read_mesh_shader_table(&shader);
		// 옛 겉모습의 꼴 없는 그리기는 모프 글을 늘 넣은 프로그램 하나로 그린다.
		let is_plain = self.is_plain_draw(&table, material_base);
		let is_morphed = morph_weights.is_some() || is_plain;
		let is_direct_pass = self.direct_pass.is_some();
		let is_alpha_tested = read_draw_alpha_cutoff(options) > 0.0 && !self.direct_pass.is_some_and(|direct_pass| direct_pass.is_depth_only && direct_pass.is_depth_solid);
		let is_dissolved = read_dissolve_amount(options) > 0.0;
		options.light_set.unwrap_or(&self.light_set).get_light_environment().follow_quality_settings();
		if reachableprogram::is_recording() {
			let probe_sphere = Some(self.read_mesh_probe_sphere(draw_bounds, mesh, model_matrix, instance_count, instance_buffer, options));
			self.note_reachable_mesh(&reachablevariants::ReachableMeshDraw { mesh_material, options: ToonDrawOptions { ..*options }, instance_layout, is_instanced: instance_count > 0, is_morphed, is_plain, has_vertex_color: mesh.has_vertex_color, probe_sphere });
		}
		// 프로그램 고르기. (그림자 깊이는 조각과 인스턴스 꼴과 모프가 없으면 툰 기본 깊이와 같은 글이라 그것을 쓴다)
		let is_shadow_pass = self.renderer.is_shadow_pass;
		let mut scene_keyword_mask = 0;
		let mut indirect_mode = IndirectMode::Hemisphere;
		let mut probe_selection = ReflectionProbeSelection::default();
		let mut probe_sphere = [0.0; 4];
		let mut baked_light_mask = 0;
		let program_key = if is_shadow_pass {
			let is_default_depth = !is_alpha_tested && !is_dissolved && instance_layout.is_none() && !is_morphed && !is_lod_faded && material_base.get_vertex_chunk().is_empty() && self.program_set_table.contains_key(&(0, 0, 0)) && shader.get_name().starts_with("vanilla/");
			if is_default_depth {
				None
			}
			else {
				let material_keyword_mask = table.read_depth_keyword_mask(mesh_material, self.get_color_space(), is_alpha_tested, is_dissolved, mesh.has_vertex_color);
				let request = self.create_mesh_program_request(material_base, instance_layout, ShaderPass::ShadowCaster, is_morphed, is_lod_faded, is_alpha_tested, false, material_keyword_mask, if is_plain { table.plain_draw } else { 0 }, IndirectMode::Hemisphere);
				Some(self.ensure_mesh_program(gl, &shader, material_base, &request))
			}
		}
		else {
			let material_keyword_mask = table.read_draw_keyword_mask(mesh_material, self.get_color_space(), is_alpha_tested, is_dissolved, is_draw_alpha_ignored(options), mesh.has_vertex_color);
			let body_plan = self.read_mesh_body_plan(&shader, &table, material_base, material_keyword_mask, options, is_plain, instance_count > 0, &|| self.read_mesh_probe_sphere(draw_bounds, mesh, model_matrix, instance_count, instance_buffer, options));
			scene_keyword_mask = body_plan.scene_keyword_mask;
			indirect_mode = body_plan.indirect_mode;
			probe_selection = body_plan.probe_selection;
			probe_sphere = body_plan.probe_sphere;
			baked_light_mask = body_plan.baked_light_mask;
			let Some(is_ambient_occlusion) = self.read_mesh_ambient_occlusion(gl, &shader, material_base, material_keyword_mask, scene_keyword_mask, self.ambient_occlusion_input.is_some()) else {
				return;
			};
			let request = self.create_mesh_program_request(material_base, instance_layout, self.mesh_body_pass, is_morphed, is_lod_faded, false, is_ambient_occlusion, material_keyword_mask, scene_keyword_mask, indirect_mode);
			Some(self.ensure_mesh_program(gl, &shader, material_base, &request))
		};
		if program_key.is_some_and(|program_key| !matches!(self.mesh_program_table.get(&program_key), Some(Some(_)))) {
			return;
		}
		let is_skinned = mesh.is_skinned && options.joint_matrices.is_some();
		let is_instanced = instance_count > 0;
		let (body_vertex_array, instanced_mode) = match instance_buffer {
			Some(instance_buffer) => {
				let Some((body_vertex_array, _)) = self.read_instance_vertex_arrays(gl, mesh, instance_buffer) else {
					return;
				};
				if !instance_buffer.layout.has_tint() {
					gl.set_device_constant_attribute(INSTANCE_TINT_LOCATION, [1.0; 4]);
				}
				(body_vertex_array, if instance_buffer.layout.has_matrix() { 1.0 } else { 2.0 })
			}
			None => {
				(mesh.body_vertex_array, if is_instanced { 1.0 } else { 0.0 })
			}
		};
		let body_vertex_array = batch_vertex_arrays.map_or(body_vertex_array, |batch_vertex_arrays| batch_vertex_arrays.0);
		// 영구 인스턴스 버퍼의 행렬에 더할 옮김. (인스턴스 행렬 길에서만)
		let instance_origin = if instanced_mode == 1.0 { self.instance_buffer_shift } else { None };
		let body_index_count = mesh.body_index_count as usize;
		let index_start = options.index_start.min(body_index_count);
		let index_count = if options.index_count > 0 { options.index_count.min(body_index_count - index_start) } else { body_index_count - index_start };
		// 물체별 빛 목록은 프로그램 칸을 빌리기 전에 셈한다. (점광 자리 칸을 고친다)
		let is_point_light_listed = scene_keyword_mask & POINT_LIGHT_LIST_KEYWORD_BIT != 0;
		let mut culled_point_light_count = 0;
		let mut body_vertex_array = body_vertex_array;
		let point_light_culled_mask = if scene_keyword_mask & table.point_lights != 0 && !is_point_light_listed {
			let batch_data = self.batch_data.borrow();
			let instance_data: &[f32] = if draw_bounds == DrawBounds::BatchData { &batch_data } else { &self.instance_data };
			self.renderer.read_point_light_culled_mask(options.light_set.unwrap_or(&self.light_set).get_light_environment(), draw_bounds, mesh, model_matrix, instance_count, instance_buffer, Some(material_base), options.is_culled, instance_data, TOON_INSTANCE_FLOAT_COUNT, self.instance_buffer_shift)
		}
		else {
			0
		};
		self.renderer.frame_statistics.culled_point_light_count += point_light_culled_mask.count_ones();
		let is_mirrored_draw = options.is_mirrored.unwrap_or_else(|| is_mirrored_mesh(mesh, model_matrix));
		let is_mirrored = is_mirrored_draw != self.renderer.is_frame_mirrored;
		self.apply_front_face(gl, if is_mirrored { glow::CW } else { glow::CCW });
		{
			let entry = program_key.and_then(|program_key| self.mesh_program_table.get(&program_key)).and_then(|entry| entry.as_ref());
			let program = match entry {
				Some(entry) => {
					&entry.program
				}
				None => {
					self.get_depth_program()
				}
			};
			if !is_shadow_pass || is_alpha_tested {
				mesh_material.apply_mesh_texture_quality(gl);
			}
			program.use_program(gl);
			self.upload_frame_block(gl);
			if let Some(entry) = entry.filter(|_| !is_shadow_pass) {
				self.upload_mesh_light_uniforms(gl, entry, options.light_set.unwrap_or(&self.light_set), baked_light_mask);
				if is_point_light_listed {
					let point_light_draw = PointLightDraw { draw_bounds, mesh, model_matrix, instance_count, instance_buffer, material: Some(material_base), is_culled: options.is_culled };
					let listed_vertex_array;
					(culled_point_light_count, listed_vertex_array) = self.apply_draw_point_lights(gl, program, &entry.point_light_state, options.light_set.unwrap_or(&self.light_set).get_light_environment(), &point_light_draw, baked_light_mask, 0);
					body_vertex_array = listed_vertex_array.unwrap_or(body_vertex_array);
				}
				else if scene_keyword_mask & table.point_lights != 0 {
					self.write_uniform_1i(gl, program, "pointLightCulledMask", (point_light_culled_mask | (baked_light_mask & BAKED_POINT_LIGHT_MASK)) as i32);
				}
			}
			self.upload_draw_uniforms(gl, program, model_matrix, is_skinned, instanced_mode, options.joint_matrices, instance_origin, mesh.is_skinned_drawable, instance_buffer);
			if is_morphed {
				self.upload_morph_uniforms(gl, program, mesh.morph.as_ref().filter(|_| morph_weights.is_some()), morph_weights.unwrap_or(&[]));
			}
			if is_lod_faded {
				self.write_uniform_floats(gl, program, "lodFade", 1, [lod_fade, 0.0, 0.0, 0.0]);
			}
			let is_transparent = !is_shadow_pass && !is_direct_pass && is_transparent_draw(options); // 부르는 쪽의 상태로 그리는 패스는 섞기도 부르는 쪽 것이다.
			if !is_shadow_pass || is_alpha_tested {
				let block_index = self.renderer.read_material_block_index(gl, |values| write_draw_material_block_values(values, options));
				self.renderer.bind_material_block(gl, block_index);
				self.bind_mesh_textures(gl, program, &table, mesh_material, if is_shadow_pass { &[] } else { options.textures });
			}
			if !is_shadow_pass {
				mesh_material.upload_mesh_uniforms(gl, program);
			}
			if is_dissolved {
				self.upload_dissolve_uniforms(gl, program, options);
			}
			if let Some(shadow_input) = self.read_active_shadow_input().filter(|_| scene_keyword_mask & table.shadow != 0) {
				ToonRenderer::bind_texture_2d(gl, SHADOW_TEXTURE_UNIT, shadow_input.depth_texture);
			}
			let is_shadow_extinction = scene_keyword_mask & table.shadow_extinction != 0;
			if is_shadow_extinction || scene_keyword_mask & table.character_shadow != 0 {
				self.upload_shadow_region_uniforms(gl, program, options.receives_character_shadow, if is_shadow_extinction { read_shadow_extinction(options) } else { 0.0 });
			}
			if let Some(local_shadow_input) = self.read_active_local_shadow_input().filter(|_| scene_keyword_mask & table.local_shadow != 0) {
				ToonRenderer::bind_texture_2d(gl, LOCAL_SHADOW_TEXTURE_UNIT, local_shadow_input.depth_texture);
			}
			if let Some(ambient_occlusion_input) = self.ambient_occlusion_input.as_ref().filter(|_| !is_shadow_pass) {
				ToonRenderer::bind_texture_2d(gl, AMBIENT_OCCLUSION_TEXTURE_UNIT, ambient_occlusion_input.texture);
			}
			if scene_keyword_mask & table.ambient_occlusion_color != 0 {
				self.upload_ambient_occlusion_color(gl, program);
			}
			let is_reflection = scene_keyword_mask & table.environment_reflection != 0;
			let is_harmonics = indirect_mode == IndirectMode::SphericalHarmonics;
			let probe_features = ProbeFeatures { is_light_probe: indirect_mode == IndirectMode::LightProbe, is_reflection_probe: scene_keyword_mask & table.reflection_probe != 0, is_blending: scene_keyword_mask & table.reflection_probe_blending != 0, is_lightmap: scene_keyword_mask & table.lightmap != 0, ..ProbeFeatures::default() };
			let light_set = options.light_set.unwrap_or(&self.light_set);
			if let Some(entry) = entry.filter(|_| probe_features.is_reflection_probe) {
				self.upload_reflection_probes(gl, entry, light_set.get_light_environment(), &probe_selection);
			}
			if probe_features.is_light_probe {
				ToonRenderer::upload_light_probes(gl, program, light_set, &probe_sphere);
			}
			if let Some(lightmap) = light_set.get_light_environment().read_lightmap(options.lightmap_index).filter(|_| probe_features.is_lightmap) {
				self.upload_lightmap(gl, program, lightmap, options.lightmap_scale_offset, light_set.get_light_environment().get_reflection_intensity(), scene_keyword_mask & table.lightmap_direction != 0);
			}
			if if probe_features.is_reflection_probe || probe_features.is_light_probe || probe_features.is_lightmap { probe_features.is_environment_block_used(is_harmonics, is_reflection) } else { is_reflection || is_harmonics } {
				let hemisphere_scale = if light_set.get_light_response().get_light_model().is_energy_normalized { 1.0 / std::f64::consts::PI } else { 1.0 };
				self.environment_block_buffer.bind(gl, light_set.get_light_environment(), is_reflection, hemisphere_scale);
			}
			if let Some(on_before_draw) = options.on_before_draw {
				// 확장 콜백에는 툰 그리기처럼 유닛 0 을 고른 채 넘긴다.
				Renderer3D::apply_active_texture(gl, glow::TEXTURE0);
				on_before_draw(program, gl, if is_shadow_pass { ToonProgramKind::Depth } else { ToonProgramKind::Solid });
				self.forget_uniform_values(program);
			}
			// 그리기 꼴이 준 깊이 쓰기와 깊이 비교는 재질의 깊이 쓰기와 깊이 시험 끔보다 먼저다.
			let is_material_depth_write_skipped = is_shadow_pass || is_transparent || options.depth_write.is_some();
			let is_depth_test_disabled = !is_shadow_pass && !is_direct_pass && !material_base.get_depth_test() && options.depth_compare.is_none();
			unsafe {
				if is_transparent {
					// 섞는 식은 툰 그리기와 같다. (알파 칸은 덮은 정도로 쌓고 더하기는 바꾸지 않는다)
					crate::core::glstatecache::enable(gl, glow::BLEND);
					match read_draw_blend_mode(options) {
						ToonBlendMode::Additive => {
							crate::core::glstatecache::blend_func_separate(gl, glow::ONE, glow::ONE, glow::ZERO, glow::ONE);
						}
						ToonBlendMode::Premultiplied => {
							crate::core::glstatecache::blend_func(gl, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
						}
						ToonBlendMode::Alpha => {
							crate::core::glstatecache::blend_func_separate(gl, glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
						}
					}
				}
				if is_depth_test_disabled {
					crate::core::glstatecache::disable(gl, glow::DEPTH_TEST);
				}
			}
			let is_material_depth_write_off = !is_material_depth_write_skipped && !is_direct_pass && !material_base.get_depth_write(); // 부르는 쪽의 상태로 그리는 패스는 그 패스를 연 쪽이 그리기 꼴로 준다.
			self.apply_draw_cull_mode(gl, read_draw_cull_mode(options), false);
			if is_material_depth_write_off {
				unsafe {
					gl.depth_mask(false);
				}
			}
			ToonRenderer::apply_vertex_array(gl, body_vertex_array);
			let is_shadow_depth_read = scene_keyword_mask & table.shadow != 0 && (is_shadow_extinction || scene_keyword_mask & table.shadow_compare == 0);
			if is_shadow_depth_read {
				self.bind_shadow_depth_sampler(gl, true);
			}
			let applied_render_state = if is_shadow_pass { AppliedDrawRenderState::default() } else { self.apply_options_render_state(gl, options) };
			if index_count > 0 {
				draw_triangle_range(gl, mesh.body_index_component_type, index_start, index_count, instance_count);
				crate::core::frameprofiler::count_draw(index_count, instance_count);
			}
			Renderer3D::release_draw_render_state(gl, applied_render_state);
			if is_shadow_depth_read {
				self.bind_shadow_depth_sampler(gl, false);
			}
			self.apply_draw_cull_mode(gl, read_draw_cull_mode(options), true);
			if is_material_depth_write_off {
				unsafe {
					gl.depth_mask(true);
				}
			}
			unsafe {
				if is_depth_test_disabled {
					crate::core::glstatecache::enable(gl, glow::DEPTH_TEST);
				}
				if is_transparent {
					crate::core::glstatecache::disable(gl, glow::BLEND);
				}
			}
		}
		self.renderer.frame_statistics.culled_point_light_count += culled_point_light_count;
		self.apply_front_face(gl, glow::CCW);
		if index_count > 0 {
			self.renderer.frame_statistics.draw_call_count += 1;
		}
	}

	//==============================================================================
	/// 이 그리기에 걸 점광 고르기. (원본 applyDrawPointLights, 장면의 점광이 물체마다의 한도보다 많을 때, 몸 프로그램을 쓰는 중에 부른다)
	/// - 번호 목록을 도는 프로그램: 보통 그리기는 고른 번호를 유니폼 하나로, 묶어 그린 인스턴스는 저마다 고른 번호를 인스턴스 어트리뷰트로 준다. 빛 값은 장면의 유니폼 블록에 한 번 올린다.
	/// - 그 밖의 프로그램(짓는 동안 대신 그리는 몸, 점광 유니폼을 직접 읽는 재질): 고른 점광을 여덟 칸 유니폼에 모아 올린다. 묶어 그린 인스턴스는 모두를 두르는 구로 한 번 고른다.
	/// - 영구 인스턴스 버퍼는 버퍼 전체를 물체 하나로 보고 고른다. 뿌리기(Foliage3D)의 버퍼와 set_instance_buffer_point_light_cell_size 를 부른 버퍼는 칸마다 고른 번호를 인스턴스 어트리뷰트로 준다. (CellPointLights::apply)
	///   경계를 모르는 그리기는 카메라에 가까운 빛부터 고른다.
	///
	/// # 인자
	/// - `program`: 쓰는 중인 몸 프로그램.
	/// - `program_state`: 그 프로그램이 점광을 받는 꼴.
	/// - `light_environment`: 장면 빛.
	/// - `draw`: 그리기.
	/// - `baked_light_mask`: 이 그리기가 구운 것으로 이미 받은 빛의 비트. (0 이 아니면 직접까지 구운 점광을 뺀다)
	/// - `removed_point_parts`: 여덟 칸 유니폼에서 기여를 없앨 점광 갈래. (LIGHT_UPLOAD_NO_POINT_* 의 합)
	///
	/// # 돌려줌
	/// (거른 점광 수, 대신 묶을 버텍스 어레이). (인스턴스마다의 번호를 읽는 그리기만 버텍스 어레이가 있다)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn apply_draw_point_lights(&self, gl: &crate::GlContext, program: &ShaderProgram, program_state: &PointLightProgramState, light_environment: &LightEnvironment, draw: &PointLightDraw, baked_light_mask: u32, removed_point_parts: u32) -> (u32, Option<GlVertexArray>) {
		let mut point_light_list = self.point_light_list.borrow_mut();
		let render_origin = self.renderer.get_render_origin();
		let shadow_lights: &[ShadowAtlasLight] = self.read_active_local_shadow_input().map_or(&[], |local_shadow_input| &local_shadow_input.light_list);
		let record_index = point_light_list.read_record(gl, light_environment, render_origin, shadow_lights.iter().map(|shadow_light| shadow_light.light_index));
		let choice = PointLightChoice {
			limit: light_environment.get_point_light_count(),
			is_bounds_trusted: draw.is_culled && draw.draw_bounds != DrawBounds::Unknown && draw.material.is_none_or(|material| material.get_vertex_chunk().is_empty()),
			is_baked_skipped: baked_light_mask != 0,
		};
		if program_state.is_listed {
			point_light_list.bind(gl, record_index, light_environment);
		}
		let record = point_light_list.get_record(record_index);
		let light_count = record.get_light_count();
		let instance_bounds = draw.mesh.probe_bounds.unwrap_or((draw.mesh.bounding_center, draw.mesh.bounding_radius));
		let batch_data = self.batch_data.borrow();
		let instance_data: &[f32] = if draw.draw_bounds == DrawBounds::BatchData { &batch_data } else { &self.instance_data };
		if program_state.is_listed && matches!(draw.draw_bounds, DrawBounds::InstanceData | DrawBounds::BatchData) {
			let instance_draw = InstancePointLightDraw { mesh: draw.mesh, bounds: instance_bounds, instance_data, instance_count: draw.instance_count.max(0) as usize };
			let applied = if draw.draw_bounds == DrawBounds::BatchData {
				let mut slot_list = self.batch_slots.borrow_mut();
				slot_list.get_mut(self.batch_slot_index).and_then(|slot| {
					let (instance_buffer, serial) = (slot.buffer, slot.serial);
					slot.vertex_arrays.iter_mut().find(|entry| entry.mesh_id == draw.mesh.mesh_id).and_then(|entry| InstancePointLights::apply(gl, &mut entry.point_lights, record, &instance_draw, instance_buffer, &choice, Some(serial)))
				})
			}
			else {
				InstancePointLights::apply(gl, &mut draw.mesh.point_lights.borrow_mut(), record, &instance_draw, draw.mesh.instance_buffer, &choice, None)
			};
			if let Some((maximum_count, vertex_array)) = applied {
				self.write_uniform_floats(gl, program, POINT_LIGHT_LIST_UNIFORM_NAME, 4, [-1.0, 0.0, 0.0, 0.0]);
				return ((light_count - maximum_count) as u32, Some(vertex_array));
			}
			// 인스턴스 버퍼를 짓지 못했으면 묶음을 물체 하나로 보고 고른다.
		}
		if let Some(instance_buffer) = draw.instance_buffer.filter(|_| program_state.is_listed) {
			if let Some((maximum_count, vertex_array)) = CellPointLights::apply(gl, record, draw.mesh, instance_buffer, self.instance_buffer_offset, draw.instance_count.max(0) as usize, &choice) {
				self.write_uniform_floats(gl, program, POINT_LIGHT_LIST_UNIFORM_NAME, 4, [-1.0, 0.0, 0.0, 0.0]);
				return ((light_count - maximum_count) as u32, Some(vertex_array));
			}
		}
		let is_sphere_known = match draw.draw_bounds {
			DrawBounds::Unknown => {
				false
			}
			DrawBounds::InstanceBuffer => {
				draw.instance_buffer.is_some_and(|instance_buffer| read_instance_buffer_sphere(draw.mesh, instance_buffer).is_some())
			}
			_ => {
				true
			}
		};
		let sphere = if is_sphere_known {
			Renderer3D::read_shifted_draw_sphere(draw.draw_bounds, draw.mesh, instance_bounds, draw.model_matrix, draw.instance_count, draw.instance_buffer, instance_data, TOON_INSTANCE_FLOAT_COUNT, self.instance_buffer_shift)
		}
		else {
			let camera_position = self.renderer.get_frame_camera().position;
			[camera_position[0] - render_origin[0], camera_position[1] - render_origin[1], camera_position[2] - render_origin[2], 0.0]
		};
		let selected = record.select_point_lights(&sphere, choice.limit, choice.is_bounds_trusted && is_sphere_known, choice.is_baked_skipped);
		let culled_count = (light_count - selected.get_indices().len()) as u32;
		if program_state.is_listed {
			self.write_uniform_floats(gl, program, POINT_LIGHT_LIST_UNIFORM_NAME, 4, selected.read_list().map(f64::from));
			return (culled_count, None);
		}
		let placed_indices = record.read_placed_indices(&selected);
		if program_state.placed_serial.get() != Some(record.get_serial()) || program_state.placed_indices.get() != placed_indices {
			program_state.placed_serial.set(Some(record.get_serial()));
			program_state.placed_indices.set(placed_indices);
			upload_point_lights(gl, program, light_environment.get_point_lights(), Some(&placed_indices), placed_indices.len(), render_origin, removed_point_parts);
		}
		self.write_uniform_1i(gl, program, "pointLightCulledMask", pointlightlist::read_empty_place_mask(&placed_indices) as i32);
		(culled_count, None)
	}

	//==============================================================================
	/// 셰이더를 든 재질의 몸을 그릴 패스 설정. (원본 setMeshBodyPass, 그리기 줄이 표면 아래 흐림의 판에 그리기 앞에 Subsurface 로, 뒤에 Forward 로)
	/// - 그 패스를 내는 셰이더의 그리기에만 바꾼다. 툰 몸은 이 값을 읽지 않는다.
	//==============================================================================
	pub(crate) fn set_mesh_body_pass(&mut self, pass: ShaderPass) {
		self.mesh_body_pass = pass;
	}

	//==============================================================================
	/// 셰이더를 든 재질의 몸이 화면 공간 반사가 바꿀 몫을 적을지 설정. (원본 setReflectionShareWritten, 그리기 줄이 부른다, 불투명한 그리기에만 켠다)
	/// - 켜면 이 화소의 밝기 가운데 간접 반사의 몫을 1 에서 뺀 값을 색 대신 알파에 적는다. 화면 공간 반사가 그 몫을 비친 색으로 바꾸고 알파를 1 로 돌린다.
	/// - 그 키워드(reflectionShare)를 갖춘 셰이더만 적는다. 처음은 꺼짐이고, 끄면 프로그램과 화면이 그대로다.
	//==============================================================================
	pub(crate) fn set_reflection_share_written(&mut self, is_written: bool) {
		self.is_reflection_share_written = is_written;
	}

	//==============================================================================
	/// 셰이더를 든 재질의 미리 지을 요청 짓기. (원본 readMeshPrewarmRequests, 그리기 줄이 담은 것 하나, 몸과 그림자 깊이, 모프 타깃이 있으면 모프를 넣은 것도)
	/// - is_dissolved 면 디졸브를 넣은 것을 짓는다. (dissolve_mode 를 준 것이면 줄이 넣은 것과 뺀 것을 둘 다 부른다)
	/// - has_vertex_color 면 모형 파일의 꼭짓점 색을 받는 것, is_reflection_share 면 화면 공간 반사가 바꿀 몫을 적는 몸을, is_subsurface_drawn 이면 표면 아래 흐림 패스도 짓는다. (원본은 담은 것의 mesh.hasVertexColor, isReflectionShare, isSubsurfaceDrawn)
	/// - 몸은 지금 받는 그림자대로와, 아직 그림자를 받지 않았으면 해 그림자를 받는 것까지 짓는다. (불러오는 화면에서 그림자 판을 걸기 전에 불러도 첫 그리기가 끊기지 않게)
	//==============================================================================
	pub(crate) fn read_mesh_prewarm_requests<'a>(&self, mesh_material: &'a dyn MeshMaterial, instance_layout: Option<&'a ToonInstanceLayout>, options: &ToonDrawOptions<'a>, is_dissolved: bool, has_morph_targets: bool, has_vertex_color: bool, casts_shadow: bool, is_reflection_share: bool, is_subsurface_drawn: bool) -> Vec<MeshProgramRequest<'a>> {
		let shader = mesh_material.get_shader();
		let table = self.read_mesh_shader_table(&shader);
		let material_base = mesh_material.get_material_base();
		let light_environment = options.light_set.unwrap_or(&self.light_set).get_light_environment();
		let is_alpha_tested = read_draw_alpha_cutoff(options) > 0.0;
		let is_lod_faded = read_lod_fade(options.lod_fade) < 1.0;
		let material_keyword_mask = table.read_draw_keyword_mask(mesh_material, self.get_color_space(), is_alpha_tested, is_dissolved, is_draw_alpha_ignored(options), has_vertex_color);
		let (scene_keyword_mask, indirect_mode) = self.read_mesh_planned_scene(&shader, &table, material_base, material_keyword_mask, light_environment, options.receives_shadow, read_shadow_extinction(options) > 0.0, light_environment.read_lightmap(options.lightmap_index).filter(|_| instance_layout.is_none()));
		let scene_keyword_mask = scene_keyword_mask | if is_reflection_share { table.reflection_share } else { 0 };
		let mut scene_keyword_mask_list = vec![scene_keyword_mask];
		if self.is_shadow_enabled && options.receives_shadow && material_base.get_receives_shadow() && scene_keyword_mask & table.shadow == 0 && table.shadow != 0 {
			scene_keyword_mask_list.push(scene_keyword_mask | self.read_mesh_shadow_keyword_mask(&table) | if options.receives_character_shadow { table.character_shadow } else { 0 } | if read_shadow_extinction(options) > 0.0 && self.is_shadow_extinction_enabled { table.shadow_extinction } else { 0 });
		}
		// 반사 프로브를 건 장면이면 프로브를 비추는 몸도. (물체가 구역에 들 때 끊기지 않게, 찍기 전이면 찍은 뒤의 것으로 본다)
		for scene_keyword_mask in scene_keyword_mask_list.clone() {
			scene_keyword_mask_list.extend(ToonRenderer::read_probe_lit_mask(&shader, &table, material_base, material_keyword_mask, light_environment, scene_keyword_mask));
		}
		let mut request_list = Vec::new();
		for is_morphed in [false, true] {
			if is_morphed && !has_morph_targets {
				continue;
			}
			if options.is_body_drawn {
				for scene_keyword_mask in scene_keyword_mask_list.iter().copied() {
					if material_base.get_sampler_count() + shader.read_sampler_count(material_keyword_mask, scene_keyword_mask) <= SHADER_MAXIMUM_SAMPLERS {
						for pass in [ShaderPass::Forward, ShaderPass::Subsurface] {
							if pass == ShaderPass::Forward || is_subsurface_drawn {
								request_list.push(MeshProgramRequest { mesh_material, instance_layout, pass, is_morphed, is_lod_faded, is_alpha_tested: false, material_keyword_mask, scene_keyword_mask, indirect_mode });
							}
						}
					}
				}
			}
			let is_default_depth = !is_alpha_tested && !is_dissolved && instance_layout.is_none() && !is_morphed && !is_lod_faded && material_base.get_vertex_chunk().is_empty() && shader.get_name().starts_with("vanilla/");
			if casts_shadow && !is_default_depth {
				request_list.push(MeshProgramRequest { mesh_material, instance_layout, pass: ShaderPass::ShadowCaster, is_morphed, is_lod_faded, is_alpha_tested, material_keyword_mask: table.read_depth_keyword_mask(mesh_material, self.get_color_space(), is_alpha_tested, is_dissolved, has_vertex_color), scene_keyword_mask: 0, indirect_mode: IndirectMode::Hemisphere });
			}
		}
		request_list
	}

	//==============================================================================
	/// 셰이더를 든 재질의 프로그램 미리 짓기 맡기기. (원본 startMeshPrewarm, is_deferred 면 맡기고 칸을 돌려주고, 아니면 그 자리에서 짓는다)
	/// - is_ambient_occlusion_colored 면 몸의 장면 낱말에 모서리 어둠의 색을 더한다. (원본은 readMeshPrewarmRequests 의 셋째 인자, 줄 여럿이면 어느 줄이든 켠 것)
	//==============================================================================
	fn start_mesh_prewarm(&mut self, gl: &crate::GlContext, mesh_request_list: &[MeshProgramRequest], is_ambient_occlusion: bool, is_ambient_occlusion_colored: bool, is_deferred: bool) -> Vec<PendingKey> {
		let mut unit_list = Vec::new();
		for mesh_request in mesh_request_list {
			let shader = mesh_request.mesh_material.get_shader();
			let material_base = mesh_request.mesh_material.get_material_base();
			let sampler_count = material_base.get_sampler_count() + shader.read_sampler_count(mesh_request.material_keyword_mask, mesh_request.scene_keyword_mask);
			let is_ambient_occlusion_drawn = is_ambient_occlusion && mesh_request.pass != ShaderPass::ShadowCaster && sampler_count < SHADER_MAXIMUM_SAMPLERS;
			let occlusion_color_mask = if is_ambient_occlusion_colored && mesh_request.pass != ShaderPass::ShadowCaster { self.read_mesh_shader_table(&shader).ambient_occlusion_color } else { 0 };
			let request = self.create_mesh_program_request(material_base, mesh_request.instance_layout, mesh_request.pass, mesh_request.is_morphed, mesh_request.is_lod_faded, mesh_request.is_alpha_tested, is_ambient_occlusion_drawn, mesh_request.material_keyword_mask, mesh_request.scene_keyword_mask | occlusion_color_mask, mesh_request.indirect_mode);
			if !is_deferred {
				self.ensure_mesh_program(gl, &shader, material_base, &request);
				continue;
			}
			let key = ShaderProgramCache::read_program_key(&shader, &request);
			if self.mesh_program_table.contains_key(&key) || self.program_cache.has_pending_build(&key) || self.unlisted_program_keys.contains(&key) {
				continue;
			}
			// 컨텍스트를 잃은 탓 같은 실패는 그릴 때 다시 짓고 알린다.
			if let Ok(program) = ShaderProgramCache::start_program(gl, &shader, &request, true) {
				self.program_cache.set_pending_build(key, ShaderPendingBuild { program_list: vec![program], name: ToonRenderer::read_mesh_material_name(material_base) });
				unit_list.push(PendingKey::Mesh(key));
			}
		}
		unit_list
	}

	//==============================================================================
	/// 세 프로그램 지우기.
	//==============================================================================
	fn delete_program_set(gl: &crate::GlContext, program_set: &ToonProgramSet) {
		if let Some(solid) = program_set.solid.as_ref() {
			solid.program.destroy(gl);
		}
		program_set.outline.program.destroy(gl);
		program_set.depth.program.destroy(gl);
	}

	//==============================================================================
	/// 빛 묶음 짓기. (그리기마다 ToonDrawOptions 의 light_set 으로 줄 것, 기본 빛과 같은 값으로 시작)
	///
	/// # 돌려줌
	/// 기본 빛과 같은 값으로 시작하는 새 빛 묶음.
	//==============================================================================
	pub fn create_light_set(&self) -> ToonLightSet {
		ToonLightSet::new()
	}

	//==============================================================================
	/// 기본 빛 묶음 반환.
	///
	/// # 돌려줌
	/// 기본 빛 묶음.
	//==============================================================================
	pub fn get_light_set(&self) -> &ToonLightSet {
		&self.light_set
	}

	//==============================================================================
	/// 기본 빛 묶음 반환. (고칠 때)
	///
	/// # 돌려줌
	/// 기본 빛 묶음. (고칠 수 있는 참조)
	//==============================================================================
	pub fn get_light_set_mut(&mut self) -> &mut ToonLightSet {
		&mut self.light_set
	}

	//==============================================================================
	/// 빈 그림자 텍스처 짓기. (1x1 깊이 1, 비교 샘플링)
	//==============================================================================
	fn create_empty_shadow_texture(gl: &crate::GlContext) -> Result<GlTexture, String> {
		create_on_unit(gl, SHADOW_TEXTURE_UNIT, || {
			// 웹의 glow 는 깊이 바이트를 u32 배열로 보므로 4 바이트 맞춘 u32 에서 바이트를 읽는다.
			let depth_values = [u32::MAX];
			gl.create_device_texture(&TextureDescriptor {
				initial_data: Some(TextureData { format: TextureFormat::Depth24, image_list: &[index_slice_to_bytes(&depth_values)] }),
				..TextureDescriptor::new_plane("EmptyShadow", TextureFormat::Depth24, [1, 1], SamplerDescriptor { compare: Some(CompareFunction::LessEqual), ..SamplerDescriptor::new(false, MipmapFilter::None, WrapMode::ClampToEdge) })
			})
		})
	}

	//==============================================================================
	/// 렌더러 지우기. (모든 프로그램과 빈 텍스처, 프레임 블록과 재질 블록 버퍼는 Renderer3D 가, 모형과 인스턴스 버퍼와 텍스처는 따로)
	///
	/// # 인자
	/// - `gl`: 렌더러를 지은 GL 컨텍스트.
	//==============================================================================
	pub fn destroy(&self, gl: &crate::GlContext) {
		for program_set in self.program_set_table.values().flatten() {
			ToonRenderer::delete_program_set(gl, program_set);
		}
		for entry in self.ambient_occlusion_program_table.values().flatten().filter_map(|ambient_occlusion_set| ambient_occlusion_set.solid.as_ref()).chain(self.solid_variant_table.values().flatten()).chain(self.depth_variant_table.values().flatten()).chain(self.outline_variant_table.values().flatten()).chain(self.fake_shadow_table.values().flatten()) {
			entry.program.destroy(gl);
		}
		for entry in self.mesh_program_table.values().flatten() {
			entry.program.destroy(gl);
		}
		self.hair_shadow_target.borrow_mut().destroy(gl);
		self.program_cache.destroy(gl);
		self.uniform_slot_table.borrow_mut().clear();
		clear_block_cache(gl, &mut self.outline_blocks.borrow_mut()); // 재질 블록은 Renderer3D 가 지운다.
		self.environment_block_buffer.destroy(gl);
		self.point_light_list.borrow_mut().destroy(gl);
		if let Some(mut sky_renderer) = self.sky_renderer.borrow_mut().take() {
			sky_renderer.destroy(gl);
		}
		for slot_list in [&self.batch_slots, &self.shadow_batch_slots] {
			for slot in slot_list.borrow_mut().drain(..) {
				ToonRenderer::delete_batch_slot(gl, slot);
			}
		}
		gl.delete_device_texture(self.empty_shadow_texture);
		if let Some(shadow_depth_sampler) = self.shadow_depth_sampler.take() {
			gl.delete_device_sampler(shadow_depth_sampler);
		}
		gl.delete_device_texture(self.white_texture);
		self.renderer.destroy(gl);
	}

	//==============================================================================
	/// 단계 콜백을 부르기 전에 유닛 0 을 고르기. (원본 pauseTrustedOptions(true) 의 activeTexture, 그리기가 고른 유닛을 0 으로 되돌리지 않으므로 콜백에는 지금까지처럼 유닛 0 을 고른 채 넘긴다)
	//==============================================================================
	pub(crate) fn select_first_unit(&self, gl: &crate::GlContext) {
		Renderer3D::apply_active_texture(gl, glow::TEXTURE0);
	}

	//==============================================================================
	/// 그리기 하나가 절두체 안에 드는지. (is_visible 과 같은데 렌더 원점과 꼴의 world_offset 으로 옮긴 행렬로 본다, 그리기 줄이 거를 때, 원본 isDrawVisible)
	//==============================================================================
	pub(crate) fn is_draw_visible(&self, mesh: &ToonMesh, model_matrix: &Matrix4, options: &ToonDrawOptions) -> bool {
		let shifted_matrix = self.read_shifted_model_matrix(model_matrix, options.world_offset);
		self.is_visible(mesh, &shifted_matrix)
	}

	//==============================================================================
	/// 경계 구가 절두체 안에 드는지. (모형 행렬로 옮긴 가운데, 가장 큰 크기를 곱한 반지름)
	///
	/// # 인자
	/// - `mesh`: create_mesh 의 결과.
	/// - `model_matrix`: 모형 행렬.
	///
	/// # 돌려줌
	/// 절두체 안에 들면 true.
	//==============================================================================
	pub fn is_visible(&self, mesh: &ToonMesh, model_matrix: &Matrix4) -> bool {
		let center = mesh.bounding_center;
		let transformed_center = model_matrix.transform_point(center[0], center[1], center[2]);
		let radius = mesh.bounding_radius * read_maximum_scale(model_matrix);
		self.renderer.frustum_planes.iter().all(|plane| plane[0] * transformed_center.x + plane[1] * transformed_center.y + plane[2] * transformed_center.z + plane[3] >= -radius)
	}

	//==============================================================================
	/// 모형 하나 그리기. (그림자 패스면 깊이만, 화면 밖이면 건너뛴다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh`: create_mesh 의 결과.
	/// - `model_matrix`: 모형 행렬.
	/// - `options`: 그리기 꼴. (ToonDrawOptions, 머리말)
	///
	/// # 예제
	/// 노멀 맵과 상자 투영 (UV 있는 구에 노멀 맵, UV 없는 팔면체에 상자 투영 무늬)
	/// ```rust,no_run
	/// use vanilla::{create_octahedron_geometry, create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, ToonTextureOptions, Vector3};
	///
	/// fn draw_normal_mapped(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut sphere_builder = MeshBuilder::new();
	/// 	sphere_builder.add_part(&create_sphere_geometry(0.6, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#c8b8a0", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let sphere_mesh = renderer.create_mesh(gl, &sphere_builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut rock_builder = MeshBuilder::new();
	/// 	rock_builder.add_part(&create_octahedron_geometry(0.7), &Matrix4::create_identity(), "#ffffff", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let rock_mesh = renderer.create_mesh(gl, &rock_builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut normal_data = vec![0u8; 4 * 4 * 4];
	/// 	for index in 0..16 {
	/// 		let texel: [u8; 4] = if (index / 4) % 2 == 0 { [128, 204, 230, 255] } else { [128, 52, 230, 255] };
	/// 		normal_data[index * 4..index * 4 + 4].copy_from_slice(&texel);
	/// 	}
	/// 	let normal_texture = renderer.create_texture(gl, 4, 4, &normal_data, ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_color_data: false, ..ToonTextureOptions::default() })?;
	/// 	let checker_texture = renderer.create_texture(gl, 2, 2, &[240, 240, 240, 255, 40, 40, 40, 255, 40, 40, 40, 255, 240, 240, 240, 255], ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_filtered: false, ..ToonTextureOptions::default() })?;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.0, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	renderer.draw_mesh(gl, &sphere_mesh, &Matrix4::create_translation(-0.8, 0.0, 0.0), ToonDrawOptions { normal_texture: Some(normal_texture), normal_scale: 1.5, uv_transform: [0.0, 0.0, 6.0, 6.0], ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &rock_mesh, &Matrix4::create_translation(0.8, 0.0, 0.0), ToonDrawOptions { base_color_texture: Some(checker_texture), box_projection_scale: 2.0, normal_texture: Some(normal_texture), ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	renderer.delete_texture(gl, normal_texture);
	/// 	renderer.delete_texture(gl, checker_texture);
	/// 	Ok(())
	/// }
	/// ```
	///
	/// 밝기 바닥과 마스크 텍스처 (왼쪽은 그늘을 바닥까지만 어둡게, 오른쪽은 마스크 한 줄이 하이라이트와 림을 끔)
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, ToonTextureOptions, Vector3};
	///
	/// fn draw_masked(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.6, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#d0a080", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	renderer.set_specular(0.6, 64.0, 0.0, [1.0, 1.0, 1.0]);
	/// 	renderer.set_rim_light([0.5, 0.55, 0.7], 3.0, 0.2, 1.0);
	/// 	let mask_data = [255, 255, 255, 0, 255, 255, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0];
	/// 	let mask_texture = renderer.create_texture(gl, 2, 2, &mask_data, ToonTextureOptions { is_mipmapped: false, is_filtered: false, is_color_data: false, ..ToonTextureOptions::default() })?;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.0, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(-0.8, 0.0, 0.0), ToonDrawOptions { minimum_brightness: 0.5, ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(0.8, 0.0, 0.0), ToonDrawOptions { mask_texture: Some(mask_texture), minimum_brightness: 0.3, ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	renderer.delete_texture(gl, mask_texture);
	/// 	Ok(())
	/// }
	/// ```
	///
	/// 그늘 경계 옮김과 밝기 천장 (왼쪽은 마스크 A 가 위 절반은 빛 쪽, 아래 절반은 그늘 쪽으로 경계를 옮김, 오른쪽은 센 해에도 확산 몫이 바탕색 x 0.8 을 넘지 않음)
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, ToonTextureOptions, Vector3};
	///
	/// fn draw_graded(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.6, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#d0a080", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	renderer.set_light([-0.4, -1.0, -0.3], [2.0, 1.9, 1.8], [0.3, 0.3, 0.35], [0.1, 0.1, 0.1]);
	/// 	renderer.set_light_intensity_limited(false);
	/// 	let grade_data = [255, 255, 255, 230, 255, 255, 255, 230, 255, 255, 255, 25, 255, 255, 255, 25];
	/// 	let grade_texture = renderer.create_texture(gl, 2, 2, &grade_data, ToonTextureOptions { is_mipmapped: false, is_filtered: false, is_color_data: false, ..ToonTextureOptions::default() })?;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.0, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(-0.8, 0.0, 0.0), ToonDrawOptions { mask_texture: Some(grade_texture), shade_grade_strength: 0.4, ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(0.8, 0.0, 0.0), ToonDrawOptions { maximum_brightness: 0.8, ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	renderer.delete_texture(gl, grade_texture);
	/// 	Ok(())
	/// }
	/// ```
	///
	/// 그늘 색 텍스처, 얼굴 그림자 맵, 머리카락 이방성 하이라이트 (왼쪽부터, 얼굴 맵은 u 가 커질수록 문턱이 커지는 기울기)
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonHairTangentAxis, ToonPartOptions, ToonRenderer, ToonShadeColorBlend, ToonTextureOptions, Vector3};
	///
	/// fn draw_stylized(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.45, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#f0d8c8", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let shade_color_texture = renderer.create_texture(gl, 1, 1, &[200, 120, 150, 255], ToonTextureOptions { is_mipmapped: false, ..ToonTextureOptions::default() })?;
	/// 	let mut face_shadow_data = vec![0u8; 16 * 4];
	/// 	for index in 0..16 {
	/// 		let threshold = (index as f64 / 15.0 * 255.0).round() as u8;
	/// 		face_shadow_data[index * 4..index * 4 + 4].copy_from_slice(&[threshold, threshold, threshold, 255]);
	/// 	}
	/// 	let face_shadow_texture = renderer.create_texture(gl, 16, 1, &face_shadow_data, ToonTextureOptions { is_mipmapped: false, is_color_data: false, ..ToonTextureOptions::default() })?;
	/// 	renderer.set_sun_direction([-0.8, -0.3, -0.5]);
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.5, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(-1.0, 0.0, 0.0), ToonDrawOptions { shade_color_texture: Some(shade_color_texture), shade_color_blend: ToonShadeColorBlend::Multiply, ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { face_shadow_texture: Some(face_shadow_texture), face_forward: [0.0, 0.0, 1.0], face_right: [1.0, 0.0, 0.0], face_shadow_softness: 0.04, ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(1.0, 0.0, 0.0), ToonDrawOptions { hair_highlight_strength: 0.7, hair_highlight_exponent: 60.0, hair_highlight_secondary_strength: 0.4, hair_tangent_axis: ToonHairTangentAxis::V, ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	renderer.delete_texture(gl, shade_color_texture);
	/// 	renderer.delete_texture(gl, face_shadow_texture);
	/// 	Ok(())
	/// }
	/// ```
	///
	/// LOD 교차 페이드 (나가는 공은 0.4, 들어오는 상자는 -0.4 로 같은 자리를 엇갈린 디더로 나눠 그린다, 원본 drawMesh 의 같은 예제)
	/// ```rust,no_run
	/// use vanilla::{create_box_geometry, create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, Vector3};
	///
	/// fn draw_cross_fade(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut sphere_builder = MeshBuilder::new();
	/// 	sphere_builder.add_part(&create_sphere_geometry(0.6, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#d0a080", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let sphere_mesh = renderer.create_mesh(gl, &sphere_builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut box_builder = MeshBuilder::new();
	/// 	box_builder.add_part(&create_box_geometry(1.0, 1.0, 1.0), &Matrix4::create_identity(), "#d0a080", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let box_mesh = renderer.create_mesh(gl, &box_builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 1.0, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	// Outgoing level keeps the pixels under 0.4, incoming level keeps the rest. (complementary dither)
	/// 	renderer.draw_mesh(gl, &sphere_mesh, &Matrix4::create_identity(), ToonDrawOptions { lod_fade: 0.4, ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &box_mesh, &Matrix4::create_identity(), ToonDrawOptions { lod_fade: -0.4, ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	renderer.delete_mesh(gl, sphere_mesh);
	/// 	renderer.delete_mesh(gl, box_mesh);
	/// 	Ok(())
	/// }
	/// ```
	///
	/// 해 방향 덮기와 꼭짓점 그늘 (왼쪽은 모형을 돌려도 모형의 왼쪽 위가 밝음, 가운데는 카메라 왼쪽 위에서 비춤, 오른쪽은 무늬 칸 x 로 문턱을 옮기고 y 로 확산을 줄임, 원본 drawMesh 의 같은 예제)
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, ToonSunDirectionBlend, ToonSunDirectionSpace, ToonVertexDetailChannel, Vector3};
	///
	/// fn draw_sun_override(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.45, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#f0d8c8", ToonPartOptions { has_outline: true, detail: [0.7, 0.5, 0.0, 0.0], ..ToonPartOptions::default() });
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.5, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	let mut turned = Matrix4::create_translation(-1.0, 0.0, 0.0);
	/// 	turned.multiply(&Matrix4::create_rotation_y(1.2));
	/// 	renderer.draw_mesh(gl, &mesh, &turned, ToonDrawOptions { sun_direction_override: Some([1.0, -1.0, -0.5]), sun_direction_space: ToonSunDirectionSpace::Object, ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { sun_direction_override: Some([1.0, -1.0, -1.0]), sun_direction_space: ToonSunDirectionSpace::View, sun_direction_blend: ToonSunDirectionBlend::Replace, ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(1.0, 0.0, 0.0), ToonDrawOptions { vertex_shade_offset_channel: Some(ToonVertexDetailChannel::X), vertex_shade_offset_scale: 0.5, vertex_diffuse_channel: Some(ToonVertexDetailChannel::Y), vertex_diffuse_strength: 1.0, ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	renderer.delete_mesh(gl, mesh);
	/// 	Ok(())
	/// }
	/// ```
	///
	/// 해칭, 눈 시차, 빛남 애니메이션 (왼쪽은 그늘 쪽 해칭 무늬, 가운데는 시선을 따라 옮겨지는 눈동자, 오른쪽은 흐르고 색이 바뀌는 빛남, 원본 drawMesh 의 같은 예제)
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonPartOptions, ToonRenderer, ToonTextureOptions, Vector3};
	///
	/// fn draw_hatching_parallax_emission(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.5, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#c0c0c0", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut hatching_data = Vec::new();
	/// 	for index in 0..16 {
	/// 		hatching_data.extend_from_slice(if index % 4 == 0 { &[160, 96, 48, 0] } else { &[255, 220, 180, 120] });
	/// 	}
	/// 	let data_options = ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_color_data: false, ..ToonTextureOptions::default() };
	/// 	let color_options = ToonTextureOptions { is_mipmapped: false, is_repeated: true, ..ToonTextureOptions::default() };
	/// 	let hatching_texture = renderer.create_texture(gl, 4, 4, &hatching_data, data_options)?;
	/// 	let iris_texture = renderer.create_texture(gl, 2, 2, &[40, 90, 200, 255, 230, 230, 240, 255, 230, 230, 240, 255, 40, 90, 200, 255], color_options)?;
	/// 	let glow_texture = renderer.create_texture(gl, 4, 1, &[255, 255, 255, 255, 0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 255], color_options)?;
	/// 	renderer.set_frame_time(1.25);
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.5, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(-1.1, 0.0, 0.0), ToonDrawOptions { hatching_texture: Some(hatching_texture), hatching_scale: 8.0, hatching_strength: 0.8, ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { base_color_texture: Some(iris_texture), uv_transform: [0.0, 0.0, 8.0, 4.0], parallax_scale: 0.1, parallax_offset: 0.5, ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(1.1, 0.0, 0.0), ToonDrawOptions { emissive_color: [1.0, 0.6, 0.2], emissive_texture: Some(glow_texture), emission_scroll: [0.25, 0.0], emission_color_shift: [0.2, 0.6, 1.0], emission_color_shift_speed: 3.0, emission_view_shift: [1.0, 0.2, 0.2], emission_view_shift_amount: 0.5, ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	for texture in [hatching_texture, iris_texture, glow_texture] {
	/// 		renderer.delete_texture(gl, texture);
	/// 	}
	/// 	renderer.delete_mesh(gl, mesh);
	/// 	Ok(())
	/// }
	/// ```
	///
	/// 눈썹을 머리카락 위에 그리기 (눈썹이 스텐실에 1 을 남기고, 앞에 있는 머리카락이 1 인 자리를 피한다, 원본 drawMesh 의 같은 예제)
	/// ```rust,no_run
	/// use vanilla::{create_box_geometry, create_sphere_geometry, CompareFunction, Matrix4, MeshBuilder, StencilOperation, StencilState, ToonDrawOptions, ToonDrawQueue, ToonGeometry, ToonPartOptions, ToonRenderer, Vector3};
	///
	/// fn draw_brow_over_hair(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let create_part = |geometry: &ToonGeometry, color: &str| {
	/// 		let mut builder = MeshBuilder::new();
	/// 		builder.add_part(geometry, &Matrix4::create_identity(), color, ToonPartOptions::default());
	/// 		renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")
	/// 	};
	/// 	let face_mesh = create_part(&create_sphere_geometry(1.0, 32, 20, std::f64::consts::PI), "#f0c8a0")?;
	/// 	let brow_mesh = create_part(&create_box_geometry(0.5, 0.08, 0.1), "#503020")?;
	/// 	let hair_mesh = create_part(&create_box_geometry(1.6, 0.8, 0.1), "#a06030")?;
	/// 	let brow_stencil = StencilState { reference: 1, pass_operation: StencilOperation::Replace, ..StencilState::default() };
	/// 	let hair_stencil = StencilState { reference: 1, compare: CompareFunction::NotEqual, ..StencilState::default() };
	/// 	let mut queue = ToonDrawQueue::new();
	/// 	queue.add_mesh(&face_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 	queue.add_mesh(&brow_mesh, &Matrix4::create_translation(0.0, 0.35, 1.0), ToonDrawOptions { render_queue: 2010, stencil_state: Some(brow_stencil), ..ToonDrawOptions::default() });
	/// 	queue.add_mesh(&hair_mesh, &Matrix4::create_translation(0.0, 0.6, 1.2), ToonDrawOptions { render_queue: 2020, stencil_state: Some(hair_stencil), ..ToonDrawOptions::default() });
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 5.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	queue.draw_with_matrices(gl, &mut renderer, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	Ok(())
	/// }
	/// ```
	///
	/// 디졸브 셋 (왼쪽은 모형 자리로 아래부터, 가운데는 UV 와 잡음, 오른쪽은 컨트롤 텍스처 A, 원본 drawMesh 의 같은 예제)
	/// ```rust,no_run
	/// use vanilla::{create_sphere_geometry, Matrix4, MeshBuilder, ToonDissolveMode, ToonDrawOptions, ToonPartOptions, ToonRenderer, ToonTextureOptions, Vector3};
	///
	/// fn draw_dissolve(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_sphere_geometry(0.5, 32, 16, std::f64::consts::PI), &Matrix4::create_identity(), "#80a0d0", ToonPartOptions { outline_width: 0.02, ..ToonPartOptions::default() });
	/// 	let mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut mask_pixels = vec![0u8; 16 * 16 * 4];
	/// 	for index in 0..16 * 16 {
	/// 		mask_pixels[index * 4 + 3] = (index % 16) as u8 * 17;
	/// 	}
	/// 	let control_texture = renderer.create_texture(gl, 16, 16, &mask_pixels, ToonTextureOptions { is_mipmapped: false, is_repeated: true, is_color_data: false, ..ToonTextureOptions::default() })?;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.5, 4.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(-1.1, 0.0, 0.0), ToonDrawOptions { dissolve_mode: ToonDissolveMode::Position, dissolve_amount: 0.4, dissolve_origin: [0.0, -0.5, 0.0], dissolve_color: [1.0, 0.6, 0.2], dissolve_emission: 2.0, ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_identity(), ToonDrawOptions { dissolve_mode: ToonDissolveMode::Uv, dissolve_amount: 0.5, dissolve_noise_strength: 0.6, dissolve_noise_scale: 12.0, ..ToonDrawOptions::default() });
	/// 	renderer.draw_mesh(gl, &mesh, &Matrix4::create_translation(1.1, 0.0, 0.0), ToonDrawOptions { dissolve_mode: ToonDissolveMode::Mask, dissolve_amount: 0.5, control_texture: Some(control_texture), dissolve_edge_width: 0.1, ..ToonDrawOptions::default() });
	/// 	renderer.end_frame(gl);
	/// 	renderer.delete_texture(gl, control_texture);
	/// 	renderer.delete_mesh(gl, mesh);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn draw_mesh(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, model_matrix: &Matrix4, options: ToonDrawOptions) {
		self.draw_mesh_with_options(gl, mesh, model_matrix, &options);
	}

	//==============================================================================
	/// 모형 하나 그리기. (draw_mesh 의 본체, 꼴이 커서 빌려 받는다, 그리기 줄이 부른다)
	//==============================================================================
	pub(crate) fn draw_mesh_with_options(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, model_matrix: &Matrix4, options: &ToonDrawOptions) {
		let model_matrix = &self.read_shifted_model_matrix(model_matrix, options.world_offset);
		if options.is_culled && !self.is_visible(mesh, model_matrix) {
			self.renderer.frame_statistics.culled_object_count += 1;
			return;
		}
		self.renderer.frame_statistics.drawn_object_count += 1;
		self.draw_bounds = DrawBounds::Model;
		self.draw_with_count(gl, mesh, model_matrix, 0, options, None, DRAW_PART_ALL, None);
	}

	//==============================================================================
	/// 모형 하나의 가짜 그림자 그리기. (원본 drawMeshFakeShadow, 꼴의 is_fake_shadow 를 주지 않아도 그린다, 그림자 패스에서는 그리지 않는다)
	/// - 그리기 줄에 담을 때는 꼴에 is_fake_shadow: true 를 준다. 꼴과 셈은 ToonDrawOptions 의 is_fake_shadow 에 있다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh`: create_mesh 의 결과. (그림자를 드리울 모형, 흔히 머리카락)
	/// - `model_matrix`: 모형 행렬.
	/// - `options`: draw_mesh 와 같다. fake_shadow_color, fake_shadow_offset, fake_shadow_direction 과 stencil_state, depth_compare 를 본다.
	///
	/// # 예제
	/// 머리카락이 얼굴에 드리우는 그림자 (얼굴이 51, 머리카락이 0 을 남기고 51 인 자리에만 곱한다)
	/// ```rust,no_run
	/// use vanilla::{create_box_geometry, create_sphere_geometry, CompareFunction, Matrix4, MeshBuilder, StencilOperation, StencilState, ToonDrawOptions, ToonDrawQueue, ToonGeometry, ToonPartOptions, ToonRenderer, Vector3};
	///
	/// fn draw_hair_shadow(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let create_part = |geometry: &ToonGeometry, color: &str| {
	/// 		let mut builder = MeshBuilder::new();
	/// 		builder.add_part(geometry, &Matrix4::create_identity(), color, ToonPartOptions::default());
	/// 		renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")
	/// 	};
	/// 	let face_mesh = create_part(&create_sphere_geometry(1.0, 32, 20, std::f64::consts::PI), "#f0c8a0")?;
	/// 	let hair_mesh = create_part(&create_box_geometry(1.6, 0.6, 0.1), "#a06030")?;
	/// 	let hair_matrix = Matrix4::create_translation(0.0, 0.6, 1.1);
	/// 	renderer.set_sun_direction([0.3, -1.0, -0.4]);
	/// 	let leave = |reference: u8| Some(StencilState { reference, pass_operation: StencilOperation::Replace, ..StencilState::default() });
	/// 	let inside_face = Some(StencilState { reference: 51, compare: CompareFunction::Equal, ..StencilState::default() });
	/// 	let mut queue = ToonDrawQueue::new();
	/// 	queue.add_mesh(&face_mesh, &Matrix4::create_identity(), ToonDrawOptions { stencil_state: leave(51), ..ToonDrawOptions::default() });
	/// 	queue.add_mesh(&hair_mesh, &hair_matrix, ToonDrawOptions { render_queue: 2010, stencil_state: leave(0), ..ToonDrawOptions::default() });
	/// 	queue.add_mesh(&hair_mesh, &hair_matrix, ToonDrawOptions { is_fake_shadow: true, fake_shadow_offset: 0.12, fake_shadow_color: [0.85, 0.65, 0.65], stencil_state: inside_face, ..ToonDrawOptions::default() });
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 5.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	queue.draw_with_matrices(gl, &mut renderer, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	Ok(())
	/// }
	/// ```
	///
	/// 앞머리 너머로 눈 비치기 (머리카락이 2 를 남기고, 눈을 한 번 더 가려진 자리에만 반투명으로 그린다)
	/// ```rust,no_run
	/// use vanilla::{create_box_geometry, create_sphere_geometry, CompareFunction, Matrix4, MeshBuilder, StencilOperation, StencilState, ToonDrawOptions, ToonDrawQueue, ToonGeometry, ToonPartOptions, ToonRenderer, Vector3};
	///
	/// fn draw_eye_through_hair(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let create_part = |geometry: &ToonGeometry, color: &str| {
	/// 		let mut builder = MeshBuilder::new();
	/// 		builder.add_part(geometry, &Matrix4::create_identity(), color, ToonPartOptions::default());
	/// 		renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")
	/// 	};
	/// 	let face_mesh = create_part(&create_sphere_geometry(1.0, 32, 20, std::f64::consts::PI), "#f0c8a0")?;
	/// 	let eye_mesh = create_part(&create_box_geometry(0.3, 0.3, 0.1), "#3050c0")?;
	/// 	let hair_mesh = create_part(&create_box_geometry(1.6, 0.6, 0.1), "#a06030")?;
	/// 	let eye_matrix = Matrix4::create_translation(0.3, 0.25, 1.0);
	/// 	let hair_stencil = StencilState { reference: 2, pass_operation: StencilOperation::Replace, ..StencilState::default() };
	/// 	let through_hair = StencilState { reference: 2, compare: CompareFunction::Equal, ..StencilState::default() };
	/// 	let mut queue = ToonDrawQueue::new();
	/// 	queue.add_mesh(&face_mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 	queue.add_mesh(&eye_mesh, &eye_matrix, ToonDrawOptions::default());
	/// 	queue.add_mesh(&hair_mesh, &Matrix4::create_translation(0.0, 0.5, 1.2), ToonDrawOptions { stencil_state: Some(hair_stencil), ..ToonDrawOptions::default() });
	/// 	queue.add_mesh(&eye_mesh, &eye_matrix, ToonDrawOptions { alpha: 0.4, has_outline: false, depth_compare: Some(CompareFunction::Greater), stencil_state: Some(through_hair), ..ToonDrawOptions::default() });
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 5.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	queue.draw_with_matrices(gl, &mut renderer, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 20.0));
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn draw_mesh_fake_shadow(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, model_matrix: &Matrix4, options: ToonDrawOptions) {
		if self.renderer.is_shadow_pass {
			return;
		}
		let model_matrix = &self.read_shifted_model_matrix(model_matrix, options.world_offset);
		if options.is_culled && !self.is_visible(mesh, model_matrix) {
			self.renderer.frame_statistics.culled_object_count += 1;
			return;
		}
		self.renderer.frame_statistics.drawn_object_count += 1;
		self.draw_bounds = DrawBounds::Model;
		self.draw_with_count(gl, mesh, model_matrix, 0, &options, None, DRAW_PART_FAKE_SHADOW, None);
	}

	//==============================================================================
	/// 인스턴스 여럿으로 그릴 수 있는 모형인지. (스킨 모형의 드로어블(SkinnedModel::get_drawable_mesh)은 못 한다, 처음 한 번 알린다)
	//==============================================================================
	fn is_instancing_mesh(&mut self, mesh: &ToonMesh) -> bool {
		if !mesh.is_skinned_drawable {
			return true;
		}
		if !self.is_instancing_reported {
			self.is_instancing_reported = true;
			eprintln!("ToonRenderer: 스킨 모형의 드로어블은 인스턴스 여럿으로 그릴 수 없어 건너뜁니다. (하나씩 draw_mesh, draw_skinned_model 로 그립니다)");
		}
		false
	}

	//==============================================================================
	/// 스킨 모형 하나 그리기. (원본 drawSkinnedModel, 드로어블마다 재질 하나, 뼈대와 모프는 모형의 지금 자세, 그림자 패스면 깊이만, 유니티 SkinnedMeshRenderer 처럼)
	/// - 재질: 꼴의 mesh_material(LitMaterial, SkinMaterial, UnlitMaterial)이나 material(ToonMaterial)을 주면 그것, 둘 다 주지 않으면 드로어블의 재질(모형 파일의 LitMaterial, SkinnedModel::set_material 과 get_material 로 바꾼 것)이다.
	///   툰으로 그리려면 ToonMaterial 을 준다. (조각이 없는 것도 된다) 툰의 텍스처는 꼴의 base_color_texture 같은 칸에 이 렌더러의 create_texture 로 지은 것을 준다.
	/// - 꼴(options)은 모형 전체에 건다. 드로어블마다 다르게 할 것은 drawable_options_list 에 DrawableOptions3D 로 준다. 그 드로어블은 모형 전체의 꼴 대신 그 꼴로 그리니, 모형 전체의 값을 이으려면 `..options` 로 적는다.
	///   이름은 재질 이름(material_name)이나 메시 노드의 이름이고 같은 이름이 여럿이면 모두에 걸린다. 한 드로어블에 여럿이 맞으면 목록의 뒤 것이다.
	/// - 드로어블의 차례는 그리기 차례 값(꼴의 render_queue, 재질의 get_render_queue, 정하지 않았으면 불투명 2000, 알파 시험 2450, 비치는 것 3000)이고 같으면 모형의 차례다.
	///   비치는 드로어블의 깊이 쓰기는 부르는 쪽이 정한다. 그림자 패스에서는 비치는 드로어블과 그림자를 드리우지 않는 재질(get_casts_shadow)을 건너뛴다.
	///   다른 모형과 함께 차례를 맞추고 화면 공간 바깥선과 후처리까지 받으려면 DrawQueue3D::add_skinned_model 로 담는다.
	/// - 화면 밖 거르기와 점광 고르기는 드로어블마다 지금 자세의 경계 구로, 프로브는 모형 전체의 경계 구 가운데(꼴의 probe_anchor 를 주면 그 자리)로 한다. 그리기 전에 SkinnedModel::update 나 apply_pose 로 자세를 셈한다.
	///   add_morph_target 으로 더한 모프는 SkinnedModel::upload_pending_morph_targets 를 부른 뒤부터 걸린다. (원본은 update 가 올린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `skinned_model`: 그릴 모형.
	/// - `model_matrix`: 모형 행렬.
	/// - `options`: 모형 전체에 거는 draw_mesh 의 꼴. (joint_matrices 와 morph_weights 는 모형의 것이라 읽지 않는다)
	/// - `drawable_options_list`: 드로어블마다의 꼴. (없으면 빈 목록)
	///
	/// # 예제
	/// 모형 파일의 재질 그대로, 붉은 틴트로, 한 드로어블만 빛을 받지 않는 재질로
	/// ```rust,no_run
	/// use vanilla::{DrawableKey3D, DrawableOptions3D, Matrix4, SkinnedModel, ToonDrawOptions, ToonRenderer, UnlitMaterial, Vector3};
	///
	/// fn draw_foxes(gl: &vanilla::GlContext, renderer: &mut ToonRenderer, fox: &SkinnedModel, glow_material: &UnlitMaterial) {
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(150.0, 100.0, 250.0), Vector3::create(0.0, 40.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.9, 2.0, 1.0, 1000.0));
	/// 	renderer.draw_skinned_model(gl, fox, &Matrix4::create_identity(), ToonDrawOptions::default(), &[]);
	/// 	let red_options = ToonDrawOptions { tint_color: [1.0, 0.5, 0.5, 1.0], ..ToonDrawOptions::default() };
	/// 	renderer.draw_skinned_model(gl, fox, &Matrix4::create_translation(80.0, 0.0, 0.0), red_options, &[]);
	/// 	let glow_options = DrawableOptions3D { drawable: DrawableKey3D::Index(0), options: ToonDrawOptions { mesh_material: Some(glow_material), ..red_options } };
	/// 	renderer.draw_skinned_model(gl, fox, &Matrix4::create_translation(-80.0, 0.0, 0.0), red_options, &[glow_options]);
	/// 	renderer.end_frame(gl);
	/// }
	/// ```
	//==============================================================================
	pub fn draw_skinned_model(&mut self, gl: &crate::GlContext, skinned_model: &SkinnedModel, model_matrix: &Matrix4, options: ToonDrawOptions, drawable_options_list: &[DrawableOptions3D]) {
		let mut draw_list = std::mem::take(&mut self.skinned_draw_list);
		draw_list.clear();
		for drawable_index in 0..skinned_model.get_drawable_list().len() {
			let Some(draw_options) = read_skinned_draw_options(skinned_model, drawable_index, &options, drawable_options_list) else {
				continue;
			};
			let is_transparent = is_transparent_draw(&draw_options);
			let casts_shadow = read_draw_material_base(&draw_options).is_none_or(|material_base| material_base.get_casts_shadow());
			if self.renderer.is_shadow_pass && (is_transparent || !casts_shadow) {
				continue;
			}
			draw_list.push((read_options_render_queue(&draw_options, is_transparent), drawable_index));
		}
		// 그리기 차례 값이 작은 것부터, 같으면 모형의 차례로. (드로어블 자리가 오름차순이라 짝으로 견준다)
		draw_list.sort_unstable();
		for (_, drawable_index) in draw_list.iter() {
			if let (Ok(mesh), Some(draw_options)) = (skinned_model.get_drawable_mesh(*drawable_index), read_skinned_draw_options(skinned_model, *drawable_index, &options, drawable_options_list)) {
				self.draw_mesh(gl, mesh, model_matrix, draw_options);
			}
		}
		self.skinned_draw_list = draw_list;
	}

	//==============================================================================
	/// 같은 모형 여럿을 한 번에 그리기. (GPU 인스턴싱, 화면 밖 인스턴스는 걸러 남은 것만 올린다)
	/// - 뼈대 모형은 모든 인스턴스가 같은 자세다. (options 의 joint_matrices)
	/// - 감기는 첫 인스턴스의 행렬로 가린다. (is_mirrored 를 주면 그것)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh`: create_mesh 의 결과.
	/// - `instance_list`: 인스턴스마다의 모형 행렬, 틴트, 빛남. (틴트는 곱하는 sRGB 와 알파, 빛남은 더하는 sRGB 와 선형 배, 모형 행렬은 아핀으로 읽는다)
	/// - `options`: draw_mesh 와 같다. (모든 인스턴스에 같게 건다)
	///
	/// # 예제
	/// 인스턴스 하나만 빛남을 더해 밝히기
	/// ```rust,no_run
	/// use vanilla::{create_octahedron_geometry, Matrix4, MeshBuilder, ToonDrawOptions, ToonInstance, ToonPartOptions, ToonRenderer, Vector3};
	///
	/// fn draw_glowing_rock(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	let mut builder = MeshBuilder::new();
	/// 	builder.add_part(&create_octahedron_geometry(0.3), &Matrix4::create_identity(), "#909098", ToonPartOptions { has_outline: true, ..ToonPartOptions::default() });
	/// 	let rock_mesh = renderer.create_mesh(gl, &builder.read_arrays()).ok_or("mesh failed")?;
	/// 	let mut instance_list: Vec<ToonInstance> = (0..3).map(|index| ToonInstance { model_matrix: Matrix4::create_translation(index as f64 - 1.0, 0.0, 0.0), ..ToonInstance::default() }).collect();
	/// 	instance_list[1].emissive_color = Some([1.0, 0.85, 0.3]);
	/// 	instance_list[1].emissive_intensity = 0.35;
	/// 	let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 2.0, 3.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
	/// 	renderer.begin_frame_with_matrices(gl, &view_matrix, &Matrix4::create_perspective(0.8, 1.0, 0.1, 30.0));
	/// 	renderer.draw_mesh_instanced(gl, &rock_mesh, &instance_list, ToonDrawOptions::default());
	/// 	renderer.end_frame(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn draw_mesh_instanced(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, instance_list: &[ToonInstance], options: ToonDrawOptions) {
		if !self.is_instancing_mesh(mesh) {
			return;
		}
		let mut instance_data = std::mem::take(&mut self.instance_data);
		instance_data.clear();
		let mut instance_count = 0;
		let mut first_matrix = Matrix4::create_identity();
		for instance in instance_list {
			let model_matrix = self.read_shifted_model_matrix(&instance.model_matrix, instance.world_offset.or(options.world_offset));
			if options.is_culled && !self.is_visible(mesh, &model_matrix) {
				self.renderer.frame_statistics.culled_object_count += 1;
				continue;
			}
			if instance_count == 0 {
				first_matrix = model_matrix;
			}
			let offset = instance_data.len();
			instance_data.extend_from_slice(&model_matrix.elements);
			let emissive_color = instance.emissive_color.unwrap_or([0.0, 0.0, 0.0]);
			instance_data[offset + 3] = emissive_color[0] as f32;
			instance_data[offset + 7] = emissive_color[1] as f32;
			instance_data[offset + 11] = emissive_color[2] as f32;
			instance_data[offset + 15] = if instance.emissive_color.is_some() { instance.emissive_intensity as f32 } else { 1.0 };
			instance_data.extend_from_slice(&instance.tint_color.map(|value| value as f32));
			instance_count += 1;
		}
		self.renderer.frame_statistics.drawn_object_count += instance_count;
		if instance_count > 0 {
			gl.write_device_buffer(mesh.instance_buffer, 0, float_slice_to_bytes(&instance_data), true);
			#[cfg(test)]
			count_instance_upload();
			// 물체별 빛 목록이 인스턴스마다의 행렬을 읽게 칸을 먼저 돌려놓는다.
			self.instance_data = instance_data;
			self.draw_bounds = DrawBounds::InstanceData;
			self.draw_with_count(gl, mesh, &first_matrix, instance_count as i32, &options, None, DRAW_PART_ALL, None);
			return;
		}
		self.instance_data = instance_data;
	}

	//==============================================================================
	/// 영구 인스턴스 버퍼로 그리기. (버퍼 전체의 경계로 통째 거른다, instance_count 개, 꼴에 행렬이 없으면 정점 조각이 자리를 정하고 거르지 않는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh`: create_mesh 의 결과.
	/// - `instance_buffer`: create_instance_buffer 의 결과.
	/// - `instance_count`: 그릴 인스턴스 수. (버퍼에 든 수를 넘으면 자른다)
	/// - `options`: draw_mesh 와 같다. (material 의 정점 조각이 사용자 어트리뷰트를 읽는다, is_culled 가 false 면 거르지 않는다)
	//==============================================================================
	pub fn draw_mesh_instance_buffer(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, instance_buffer: &ToonInstanceBuffer, instance_count: usize, options: ToonDrawOptions) {
		let count = instance_count.min(instance_buffer.get_instance_count());
		if count == 0 || !self.is_instancing_mesh(mesh) {
			return;
		}
		// 버퍼 전체의 월드 옮김. (카메라 상대 패스의 렌더 원점 빼기와 world_offset, 꼴에 행렬이 있으면 instanceOrigin 으로, 없으면 모형 행렬로)
		let has_shift = self.renderer.is_relative_pass || options.world_offset.is_some();
		let model_matrix = self.read_shifted_model_matrix(&Matrix4::create_identity(), options.world_offset);
		let shift = [model_matrix.elements[12] as f64, model_matrix.elements[13] as f64, model_matrix.elements[14] as f64];
		if options.is_culled {
			if let Some(mut sphere) = read_instance_buffer_sphere(mesh, instance_buffer) {
				if has_shift {
					sphere[0] += shift[0];
					sphere[1] += shift[1];
					sphere[2] += shift[2];
				}
				if !is_sphere_in_frustum(&self.renderer.frustum_planes, &sphere) {
					self.renderer.frame_statistics.culled_object_count += count as u32;
					return;
				}
			}
		}
		self.renderer.frame_statistics.drawn_object_count += count as u32;
		self.draw_bounds = DrawBounds::InstanceBuffer;
		self.instance_buffer_shift = if has_shift { Some(shift) } else { None };
		self.instance_buffer_offset = options.world_offset.unwrap_or([0.0; 3]);
		self.draw_with_count(gl, mesh, &model_matrix, count as i32, &options, Some(instance_buffer), DRAW_PART_ALL, None);
		self.instance_buffer_shift = None;
	}

	//==============================================================================
	/// 모형 하나의 바깥선만 그리기. (거르지도 세지도 않는다, 껍데기가 없거나 has_outline 이 false 거나 그림자 패스면 그리지 않는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh`: create_mesh 의 결과.
	/// - `model_matrix`: 모형 행렬.
	/// - `options`: draw_mesh 와 같다.
	//==============================================================================
	pub fn draw_mesh_outline(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, model_matrix: &Matrix4, options: ToonDrawOptions) {
		if mesh.outline_vertex_array.is_none() || !options.has_outline || options.is_fake_shadow || self.renderer.is_shadow_pass {
			return;
		}
		let model_matrix = self.read_shifted_model_matrix(model_matrix, options.world_offset);
		self.draw_with_count(gl, mesh, &model_matrix, 0, &options, None, DRAW_PART_OUTLINE, None);
	}

	//==============================================================================
	/// 프레임 블록 올리기. (원본 uploadFrameBlock, Renderer3D::upload_frame_block_with 에 툰 칸까지 쓰는 write_frame_block_values 를 넘긴다, 패스마다 한 번 고르고 묶였으면 건너뛴다)
	//==============================================================================
	fn upload_frame_block(&self, gl: &crate::GlContext) {
		self.renderer.upload_frame_block_with(gl, |values| self.write_frame_block_values(values));
	}

	//==============================================================================
	/// 프레임의 그리기 상태 걸기. (툰 유니폼 기억을 잊고 Renderer3D::apply_frame_state, 섞기 끔, 깊이 시험 LEQUAL 과 쓰기, 뒷면 가리기, 앞면 CCW, ToonDrawQueue 가 단계 콜백 뒤에 다시 건다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn apply_frame_state(&self, gl: &crate::GlContext) {
		// 단계 콜백, 화면 공간 바깥선처럼 렌더러 밖의 코드가 유니폼을 바꿨을 수 있다.
		self.forget_all_uniform_values();
		self.renderer.apply_frame_state(gl);
		self.apply_backface_depth(gl);
	}

	//==============================================================================
	/// 뒷면만 그리는 프로브 패스는 앞서 찍은 깊이보다 더 가까운 것만 칠하게 한다. (다른 프레임은 그대로)
	//==============================================================================
	fn apply_backface_depth(&self, gl: &crate::GlContext) {
		if self.is_backface_capture {
			unsafe {
				crate::core::glstatecache::depth_func(gl, glow::LESS);
			}
		}
	}

	//==============================================================================
	/// 프레임 시작. (Renderer3D::begin_frame 앞에 텍스처 품질과 품질 따르기, 받은 그림자를 맞추고, 뒤에 모서리 어둠 텍스처의 화면 원점을 읽는다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_projection_matrix`: 보기와 투영 행렬. (투영 x 보기)
	//==============================================================================
	pub fn begin_frame(&mut self, gl: &crate::GlContext, view_projection_matrix: &Matrix4) {
		self.begin_frame_with_render_origin(gl, view_projection_matrix, None);
	}

	//==============================================================================
	/// 렌더 원점을 주어 프레임 시작. (begin_frame 과 같고, 원점을 주면 그 원점을 뺀 값으로 그리는 패스다, 원본 beginFrame 의 둘째 인자)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_projection_matrix`: 보기와 투영 행렬. (투영 x 보기, render_origin 을 주면 월드 자리에서 그것을 뺀 점을 받는 행렬)
	/// - `render_origin`: 렌더 원점. (f64, None 이면 월드 원점이고 카메라 상대가 아니다)
	//==============================================================================
	pub fn begin_frame_with_render_origin(&mut self, gl: &crate::GlContext, view_projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>) {
		for material_id in std::mem::take(self.released_material_id_list.get_mut()) {
			self.delete_material_programs(gl, material_id);
		}
		self.renderer.apply_texture_quality(gl);
		self.follow_quality_settings();
		self.refresh_shadow_inputs();
		self.light_set.get_light_environment().prepare_environment(gl);
		self.forget_all_uniform_values();
		self.renderer.begin_frame_with_render_origin(gl, view_projection_matrix, render_origin);
		// 모서리 어둠 텍스처의 화면 원점. (이번 프레임 뷰포트의 왼쪽 아래)
		if let Some(ambient_occlusion_input) = self.ambient_occlusion_input.as_mut() {
			let mut viewport = [0i32; 4];
			unsafe {
				crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
			}
			ambient_occlusion_input.origin = [viewport[0] as f64, viewport[1] as f64];
		}
	}

	//==============================================================================
	/// 부르는 쪽의 상태로 그리는 패스 시작. (원본 beginDirectPass, Renderer3D::begin_direct_pass 앞에 품질, 받는 그림자, 환경을 맞춘다)
	/// - 판이 없을 때 받을 그림자(write_texture_shadow_input)와 세기(apply_shadow_strength)는 부르는 쪽이 앞에 맞춘다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_projection_elements`: 보기와 투영 행렬의 수 16.
	/// - `direct_pass`: 패스의 값.
	//==============================================================================
	pub(crate) fn begin_direct_pass(&mut self, gl: &crate::GlContext, view_projection_elements: &[f32; 16], direct_pass: DirectPass3D) {
		if !direct_pass.is_depth_only {
			self.light_set.get_light_environment().prepare_environment(gl);
		}
		self.renderer.begin_direct_pass(view_projection_elements, &direct_pass);
		// 유니폼 블록과 텍스처 묶음의 기억만 잊는다. (유니폼 값은 프로그램에 남아 그대로다)
		self.renderer.forget_all_uniform_values();
		self.outline_blocks.borrow_mut().bound_serial = 0;
		self.environment_block_buffer.forget_binding();
		self.point_light_list.borrow_mut().forget_binding();
		self.bound_reflection_probe_texture.set(None);
		self.direct_pass = Some(direct_pass);
		self.direct_first_texture = if !direct_pass.is_depth_only && self.read_active_local_shadow_input().is_some() { Some(Renderer3D::read_first_unit_texture(gl)) } else { None };
		if let Some(ambient_occlusion_input) = self.ambient_occlusion_input.as_mut().filter(|_| !direct_pass.is_depth_only) {
			let mut viewport = [0i32; 4];
			unsafe {
				crate::core::glstatecache::get_parameter_i32_slice(gl, glow::VIEWPORT, &mut viewport);
			}
			let origin = [viewport[0] as f64, viewport[1] as f64];
			if ambient_occlusion_input.origin != origin {
				ambient_occlusion_input.origin = origin;
				self.renderer.mark_frame_changed();
			}
		}
	}

	//==============================================================================
	/// 부르는 쪽의 상태로 그리는 패스 끝. (원본 endDirectPass, 점광 그림자나 툰의 그림자를 묶은 유닛 0 은 앞의 텍스처로 돌린다, 비교 깊이 텍스처가 남으면 그 유닛을 실수 샘플러로 읽는 다른 프로그램의 그리기를 GL 이 거부한다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub(crate) fn end_direct_pass(&mut self, gl: &crate::GlContext) {
		self.direct_pass = None;
		if let Some(first_texture) = self.direct_first_texture.take() {
			Renderer3D::apply_active_texture(gl, glow::TEXTURE0);
			unsafe {
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, first_texture);
			}
		}
		self.renderer.end_direct_pass(gl);
	}

	//==============================================================================
	/// 부르는 쪽의 상태로 그리는 패스가 쓸 몸의 프로그램 짓기. (원본 readDirectBodyRequests 와 buildCommonPrograms, 꼴 없는 그리기, 해 그림자 거르기 하나, 해 그림자는 받는 것으로, 프로브를 건 장면이면 프로브를 비추는 몸도)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트. (None 이면 짓지 않고 이미 지었는지만 본다)
	/// - `mesh_material`: 셰이더를 든 재질.
	/// - `shadow_filter`: 해 그림자 거르기.
	/// - `lightmap_index`: 받을 라이트맵의 자리. (없으면 None)
	///
	/// # 돌려줌
	/// 부르기 앞에 이미 모두 지었으면 true.
	//==============================================================================
	pub(crate) fn prepare_direct_body(&mut self, gl: Option<&crate::GlContext>, mesh_material: &dyn MeshMaterial, shadow_filter: ShadowFilter, lightmap_index: Option<usize>) -> bool {
		if self.texture_shadow_input.is_none() {
			self.write_texture_shadow_input(None, 0.0);
		}
		let previous_filter = self.shadow_filter;
		self.apply_shadow_filter(shadow_filter);
		if reachableprogram::is_recording() {
			self.note_reachable_mesh(&reachablevariants::ReachableMeshDraw { mesh_material, options: ToonDrawOptions { mesh_material: Some(mesh_material), receives_shadow: true, lightmap_index, ..ToonDrawOptions::default() }, instance_layout: None, is_instanced: false, is_morphed: true, is_plain: true, has_vertex_color: false, probe_sphere: None });
		}
		let shader = mesh_material.get_shader();
		let table = self.read_mesh_shader_table(&shader);
		let material_base = mesh_material.get_material_base();
		let light_environment = self.light_set.get_light_environment();
		light_environment.follow_quality_settings();
		let material_keyword_mask = table.read_draw_keyword_mask(mesh_material, self.get_color_space(), false, false, false, false);
		let (scene_keyword_mask, indirect_mode) = self.read_mesh_planned_scene(&shader, &table, material_base, material_keyword_mask, light_environment, true, false, light_environment.read_lightmap(lightmap_index));
		let mut scene_keyword_mask_list = vec![scene_keyword_mask | table.plain_draw];
		scene_keyword_mask_list.extend(ToonRenderer::read_probe_lit_mask(&shader, &table, material_base, material_keyword_mask, light_environment, scene_keyword_mask_list[0]));
		self.apply_shadow_filter(previous_filter);
		let mut is_built = true;
		for scene_keyword_mask in scene_keyword_mask_list {
			let request = self.create_mesh_program_request(material_base, None, ShaderPass::Forward, true, false, false, false, material_keyword_mask, scene_keyword_mask, indirect_mode);
			is_built &= self.prepare_direct_program(gl, &shader, material_base, &request);
		}
		is_built
	}

	//==============================================================================
	/// 부르는 쪽의 상태로 그리는 패스가 쓸 그림자 깊이의 프로그램 짓기. (원본 readDirectDepthRequest, 꼴 없는 그리기)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `mesh_material`: 셰이더를 든 재질.
	//==============================================================================
	pub(crate) fn prepare_direct_depth(&mut self, gl: &crate::GlContext, mesh_material: &dyn MeshMaterial) {
		let shader = mesh_material.get_shader();
		let table = self.read_mesh_shader_table(&shader);
		let material_base = mesh_material.get_material_base();
		let request = self.create_mesh_program_request(material_base, None, ShaderPass::ShadowCaster, true, false, false, false, 0, table.plain_draw, IndirectMode::Hemisphere);
		self.prepare_direct_program(Some(gl), &shader, material_base, &request);
	}

	//==============================================================================
	/// 셰이더를 든 재질의 프로그램 하나 짓기. (이미 지었으면 true, 아니면 gl 을 준 때만 짓고 false)
	//==============================================================================
	fn prepare_direct_program(&mut self, gl: Option<&crate::GlContext>, shader: &Shader, material_base: &MaterialBase, request: &ShaderProgramRequest) -> bool {
		let is_built = self.mesh_program_table.contains_key(&ShaderProgramCache::read_program_key(shader, request));
		if let Some(gl) = gl.filter(|_| !is_built) {
			self.ensure_mesh_program(gl, shader, material_base, request);
		}
		is_built
	}

	//==============================================================================
	/// 받는 쪽의 값 맞추기. (부르는 쪽의 상태로 그리는 패스와 그리기 줄의 앞에, 품질 따르기와 받은 그림자의 바뀐 값)
	//==============================================================================
	pub(crate) fn refresh_received_values(&mut self) {
		self.follow_quality_settings();
		self.refresh_shadow_inputs();
	}

	//==============================================================================
	/// 꼴 없는 그리기인지. (원본 isPlainDraw, 부르는 쪽의 상태로 그리는 패스가 꼴 없이 연 것, 모서리 어둠과 재질 조각이 없을 때, 장면 키워드 plainDraw 를 갖춘 옛 겉모습 Lit 셰이더만)
	//==============================================================================
	fn is_plain_draw(&self, table: &MeshShaderTable, material_base: &MaterialBase) -> bool {
		table.plain_draw != 0 && self.direct_pass.is_some_and(|direct_pass| direct_pass.is_plain) && self.ambient_occlusion_input.is_none() && material_base.get_uniform_chunk().is_empty() && material_base.get_vertex_chunk().is_empty() && material_base.get_surface_chunk().is_empty() && material_base.get_light_chunk().is_empty()
	}

	//==============================================================================
	/// 프레임 끝. (툰 유니폼 기억을 잊고 Renderer3D::end_frame, 적어 둔 상태로 돌린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn end_frame(&mut self, gl: &crate::GlContext) {
		self.forget_all_uniform_values();
		self.renderer.end_frame(gl);
	}

	//==============================================================================
	/// 카메라로 프레임 시작. (Camera3D 의 보기와 투영으로 begin_frame, 카메라 상대면 눈이 원점)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `camera`: Camera3D. (보기와 투영을 읽는다)
	//==============================================================================
	pub fn begin_frame_with_camera(&mut self, gl: &crate::GlContext, camera: &Camera3D) {
		let (view_projection_matrix, render_origin) = self.renderer.read_camera_view_projection(camera);
		self.begin_frame_with_render_origin(gl, &view_projection_matrix, render_origin);
	}

	//==============================================================================
	/// 보기와 투영 행렬로 프레임 시작. (Camera3D 없이, 투영 x 보기로 begin_frame, 카메라 상대면 보기 행렬에서 뽑은 눈이 원점)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `view_matrix`: 보기 행렬.
	/// - `projection_matrix`: 투영 행렬.
	//==============================================================================
	pub fn begin_frame_with_matrices(&mut self, gl: &crate::GlContext, view_matrix: &Matrix4, projection_matrix: &Matrix4) {
		let (view_projection_matrix, render_origin) = self.renderer.read_matrices_view_projection(view_matrix, projection_matrix);
		self.begin_frame_with_render_origin(gl, &view_projection_matrix, render_origin);
	}

	//==============================================================================
	/// 그림자 깊이 패스 시작. (툰 유니폼 기억을 잊고 Renderer3D::begin_shadow_pass, ShadowMap 의 프레임버퍼에 빛의 보기와 투영으로, 앞의 프레임버퍼와 뷰포트는 end_shadow_pass 가 돌린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shadow_map`: ShadowMap. (깊이를 그릴 곳, update_light_matrix 로 빛 행렬을 정해 둔다)
	//==============================================================================
	pub fn begin_shadow_pass(&mut self, gl: &crate::GlContext, shadow_map: &ShadowMap) {
		self.forget_all_uniform_values();
		self.renderer.begin_shadow_pass(gl, shadow_map);
	}

	//==============================================================================
	/// 캐릭터 그림자 칸의 깊이 패스 시작. (툰 유니폼 기억을 잊고 Renderer3D::begin_character_shadow_pass, 캐릭터 칸에만, 장면 칸의 깊이는 그대로, 끝은 end_shadow_pass)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shadow_map`: ShadowMap. (set_character_shadow_enabled 로 칸을 켜고 빛 행렬을 정해 둔다)
	///
	/// # 돌려줌
	/// 시작했으면 true. (캐릭터 칸이 없으면 아무것도 하지 않고 false, 그때는 end_shadow_pass 를 부르지 않는다)
	//==============================================================================
	pub fn begin_character_shadow_pass(&mut self, gl: &crate::GlContext, shadow_map: &ShadowMap) -> bool {
		self.forget_all_uniform_values();
		self.renderer.begin_character_shadow_pass(gl, shadow_map)
	}

	//==============================================================================
	/// 그림자 아틀라스 깊이 패스 시작. (툰 유니폼 기억을 잊고 Renderer3D::begin_shadow_atlas_pass, 칸마다 set_shadow_atlas_tile 뒤에 draw_mesh 가 깊이만 그린다, 끝은 end_shadow_pass)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `shadow_atlas`: ShadowAtlas.
	//==============================================================================
	pub fn begin_shadow_atlas_pass(&mut self, gl: &crate::GlContext, shadow_atlas: &ShadowAtlas) {
		self.forget_all_uniform_values();
		self.renderer.begin_shadow_atlas_pass(gl, shadow_atlas);
	}

	//==============================================================================
	/// 머리카락 깊이 판을 맞추고 그 깊이 패스 시작. (원본 readHairShadowTarget 과 beginViewDepthPass, 툰 유니폼 기억을 잊고 Renderer3D::begin_view_depth_pass, 끝은 end_shadow_pass)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	/// - `size`: [너비, 높이] 판의 크기. (픽셀)
	/// - `view_projection_matrix`: 투영 x 보기.
	/// - `render_origin`: 카메라 상대 렌더링의 렌더 원점. (아니면 None)
	///
	/// # 돌려줌
	/// 판을 짓지 못하면 시작하지 않고 Err(오류 글).
	//==============================================================================
	pub(crate) fn begin_hair_depth_pass(&mut self, gl: &crate::GlContext, size: [i32; 2], view_projection_matrix: &Matrix4, render_origin: Option<[f64; 3]>) -> Result<(), String> {
		self.forget_all_uniform_values();
		let mut hair_shadow_target = self.hair_shadow_target.borrow_mut();
		hair_shadow_target.resize(gl, size[0], size[1])?;
		self.renderer.begin_view_depth_pass(gl, &hair_shadow_target, view_projection_matrix, render_origin);
		Ok(())
	}

	//==============================================================================
	/// 그림자 깊이 패스 끝. (툰 유니폼 기억을 잊고 Renderer3D::end_shadow_pass, 프레임버퍼와 뷰포트와 상태를 돌린다)
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	//==============================================================================
	pub fn end_shadow_pass(&mut self, gl: &crate::GlContext) {
		self.forget_all_uniform_values();
		self.renderer.end_shadow_pass(gl);
	}

	//==============================================================================
	/// 프레임 블록의 값 쓰기. (FRAME_BLOCK_CHUNK 의 std140 자리, 보기와 투영과 카메라와 프레임 시각 칸은 Renderer3D 가 쓰고 여기서는 HDR, 그림자, 바깥선, 모서리 어둠, 점광 그림자 칸을 쓴다, 그림자나 점광 그림자가 없으면 그 행렬, 치우침과 아틀라스 칸은 앞의 값 그대로)
	//==============================================================================
	fn write_frame_block_values(&self, values: &mut [f32; FRAME_BLOCK_FLOAT_COUNT]) {
		self.renderer.write_frame_block_values(values);
		let shadow_input = self.read_active_shadow_input();
		let render_origin = self.renderer.render_origin;
		if let Some(shadow_input) = shadow_input {
			if self.renderer.is_relative_pass && !shadow_input.is_texture {
				let relative_light_matrix = create_relative_light_view_projection_matrix(&shadow_input.light_basis, render_origin);
				values[16..32].copy_from_slice(&relative_light_matrix.elements);
			}
			else {
				values[16..32].copy_from_slice(&shadow_input.light_view_projection_matrix.elements);
			}
		}
		values[39] = if self.is_hdr_output { 1.0 } else { 0.0 };
		let outline_distance_scale = self.outline_distance_scale;
		values[52] = outline_distance_scale[0] as f32;
		values[53] = outline_distance_scale[1] as f32;
		values[54] = outline_distance_scale[2] as f32;
		values[55] = if shadow_input.is_some() { 1.0 } else { 0.0 };
		values[58] = self.outline_fade_distance[0] as f32;
		values[59] = self.outline_fade_distance[1] as f32;
		if let Some(shadow_input) = shadow_input {
			values[60] = shadow_input.strength as f32;
			values[61] = shadow_input.texel_size as f32;
			// 해 그림자 치우침. (x 깊이, y 노멀 월드 거리, z 기울기 깊이, w 기울기 상한, read_shadow_bias, 반지름은 거르기를 따른다)
			let shadow_bias = shadow_input.bias;
			values[164] = shadow_bias[0] as f32;
			values[165] = shadow_bias[1] as f32;
			values[166] = shadow_bias[2] as f32;
			values[167] = shadow_bias[3] as f32;
		}
		// 해 그림자 거르기. (x 셈 번호, y 표본 수, z 깊이 1 의 반그림자 텍셀, w 반지름 상한 텍셀, read_shadow_filter_settings, 받을 그림자가 없으면 3x3 PCF 값)
		let shadow_filter_settings = shadow_input.map(|shadow_input| shadow_input.filter_settings).unwrap_or(DEFAULT_SHADOW_FILTER_SETTINGS);
		values[172] = shadow_filter_settings[0] as f32;
		values[173] = shadow_filter_settings[1] as f32;
		values[174] = shadow_filter_settings[2] as f32;
		values[175] = shadow_filter_settings[3] as f32;
		// 모서리 어둠 텍스처의 화면 원점. (이번 프레임 뷰포트의 왼쪽 아래, 걸지 않았으면 0)
		let ambient_occlusion_input = self.ambient_occlusion_input.as_ref();
		values[62] = ambient_occlusion_input.map(|input| input.origin[0] as f32).unwrap_or(0.0);
		values[63] = ambient_occlusion_input.map(|input| input.origin[1] as f32).unwrap_or(0.0);
		// 모서리 어둠이 직접 빛에 미치는 몫. (걸지 않았으면 0)
		values[168] = ambient_occlusion_input.map(|input| input.direct_lighting_strength as f32).unwrap_or(0.0);
		// 점광 그림자. (칸 넷의 자리, 앞, 위, 첫 칸과 점광마다의 칸 번호, 없으면 0)
		values[68..164].fill(0.0);
		if let Some(local_shadow_input) = self.read_active_local_shadow_input() {
			values[64] = local_shadow_input.grid_size as f32;
			values[65] = local_shadow_input.tile_size as f32;
			values[66] = local_shadow_input.texel_size as f32;
			values[67] = local_shadow_input.strength as f32;
			for (slot, light) in local_shadow_input.light_list.iter().take(SHADOW_ATLAS_MAXIMUM_LIGHTS).enumerate() {
				if light.light_index < TOON_MAXIMUM_POINT_LIGHTS {
					values[132 + light.light_index * 4] = (slot + 1) as f32;
				}
				let offset = slot * 4;
				values[68 + offset] = (light.position[0] - render_origin[0]) as f32;
				values[69 + offset] = (light.position[1] - render_origin[1]) as f32;
				values[70 + offset] = (light.position[2] - render_origin[2]) as f32;
				values[71 + offset] = light.near as f32;
				values[84 + offset] = light.forward[0] as f32;
				values[85 + offset] = light.forward[1] as f32;
				values[86 + offset] = light.forward[2] as f32;
				values[87 + offset] = light.far as f32;
				values[100 + offset] = light.up[0] as f32;
				values[101 + offset] = light.up[1] as f32;
				values[102 + offset] = light.up[2] as f32;
				values[103 + offset] = light.tangent as f32;
				values[116 + offset] = light.first_tile as f32;
			}
		}
	}

	//==============================================================================
	/// 캐릭터 그림자 칸과 그림자 꿰뚫음의 유니폼 올리기. (원본 uploadShadowRegionUniforms, 그 갈래를 넣은 툰 몸과 메시 꼴 Lit 만 부른다, 프로그램에 없는 유니폼과 같은 값은 건너뛴다)
	/// - 카메라 상대 패스면 캐릭터 칸의 빛 행렬도 렌더 원점을 뺀 것으로 올린다.
	//==============================================================================
	fn upload_shadow_region_uniforms(&self, gl: &crate::GlContext, program: &ShaderProgram, is_character_received: bool, shadow_extinction: f64) {
		let Some(shadow_input) = self.read_active_shadow_input() else {
			return;
		};
		if let Some(character_input) = shadow_input.character_input.as_ref() {
			let light_matrix = if self.renderer.is_relative_pass { create_relative_light_view_projection_matrix(&shadow_input.character_light_basis, self.renderer.render_origin) } else { shadow_input.character_light_view_projection_matrix };
			self.write_uniform_matrix4(gl, program, "characterLightViewProjectionMatrix", &light_matrix.elements);
			self.write_uniform_floats(gl, program, "characterShadowBias", 4, character_input.bias);
			self.write_uniform_floats(gl, program, "sceneShadowRegion", 4, character_input.regions[0]);
			self.write_uniform_floats(gl, program, "characterShadowRegion", 4, character_input.regions[1]);
			self.write_uniform_floats(gl, program, "characterShadowSettings", 2, [if is_character_received { 1.0 } else { 0.0 }, 1.0 / character_input.resolution as f64, 0.0, 0.0]);
			self.write_uniform_floats(gl, program, "characterShadowFilterSettings", 4, character_input.filter_settings);
		}
		if shadow_extinction > 0.0 {
			let character_scale = if shadow_input.character_input.is_some() { shadow_extinction * read_shadow_depth_range(&shadow_input.character_light_view_projection_matrix.elements) } else { 0.0 };
			self.write_uniform_floats(gl, program, "shadowExtinctionScale", 2, [shadow_extinction * read_shadow_depth_range(&shadow_input.light_view_projection_matrix.elements), character_scale, 0.0, 0.0]);
		}
	}

	//==============================================================================
	/// 몸 프로그램의 빛 묶음 올리기. (원본 uploadLightUniforms, 같은 묶음, 같은 판, 같은 렌더 원점, 같은 덜기면 건너뛴다)
	/// - 장면 빛(해, 바탕빛, 채움 빛, 점광)은 Renderer3D::upload_light_environment_uniforms 가, 툰 빛 반응(림, 하이라이트, 그늘 램프, 빛 색 쓰기, 세기 막기)은 여기서 올린다.
	/// - removed_light_mask 는 품질 덜기가 지웠는데 이 프로그램이 아직 가진 빛 갈래다. 그 갈래는 셰이더가 쓰지 않게 하는 값(림과 음영 림 세기 0, 하이라이트 세기 0, 램프 텍스처 끔,
	///   음영 단 0, 세기 막기 끔, 점광 갈래는 LIGHT_UPLOAD_NO_POINT_*)으로 올려 그 갈래를 지운 변형과 같은 화면이 된다.
	//==============================================================================
	fn upload_light_uniforms(&self, gl: &crate::GlContext, entry: &ToonProgramEntry, light_set: &ToonLightSet, removed_light_mask: u32, baked_light_mask: u32) {
		let render_origin = self.renderer.render_origin;
		if entry.light_set_id.get() == light_set.get_id() && entry.light_version.get() == light_set.get_version() && entry.light_origin.get() == render_origin && entry.light_removed_mask.get() == removed_light_mask && entry.light_baked_mask.get() == baked_light_mask {
			return;
		}
		entry.light_set_id.set(light_set.get_id());
		entry.light_version.set(light_set.get_version());
		entry.light_origin.set(render_origin);
		entry.light_removed_mask.set(removed_light_mask);
		entry.light_baked_mask.set(baked_light_mask);
		entry.point_light_state.placed_serial.set(None); // 여덟 칸 유니폼을 장면의 앞 점광으로 다시 쓴다. (apply_draw_point_lights 가 다시 놓는다)
		let program = &entry.program;
		let light_response = light_set.get_light_response();
		let rim_light = light_response.get_rim_light();
		let specular = light_response.get_specular();
		let shade_ramp = light_response.get_shade_ramp();
		let is_removed = |bit: u32| removed_light_mask & bit != 0;
		let mut shade_position_values = [0.0f32; TOON_MAXIMUM_BAND_STEPS];
		let mut shade_feather_values = [0.0f32; TOON_MAXIMUM_BAND_STEPS];
		let mut shade_color_values = [0.0f32; TOON_MAXIMUM_BAND_STEPS * 3];
		let shade_stop_count = shade_ramp.positions.len().min(TOON_MAXIMUM_BAND_STEPS);
		for stop_index in 0..shade_stop_count {
			shade_position_values[stop_index] = (shade_ramp.positions[stop_index]) as f32;
			shade_feather_values[stop_index] = (shade_ramp.feathers[stop_index]) as f32;
			shade_color_values[stop_index * 3..stop_index * 3 + 3].copy_from_slice(&shade_ramp.colors[stop_index].map(|value| value as f32));
		}
		self.renderer.upload_light_environment_uniforms(gl, program, light_set.get_light_environment(), read_removed_point_parts(removed_light_mask));
		clear_baked_light_uniforms(gl, program, baked_light_mask);
		unsafe {
			gl.uniform_4_f64(program.get_uniform_location(gl, "rimLight").as_ref(), rim_light.color[0], rim_light.color[1], rim_light.color[2], if is_removed(TOON_LIGHT_FEATURE_RIM) { 0.0 } else { rim_light.power });
			gl.uniform_2_f64(program.get_uniform_location(gl, "rimShape").as_ref(), rim_light.feather, rim_light.light_mask);
			let shade_rim_light = light_response.get_shade_rim_light();
			gl.uniform_4_f64(program.get_uniform_location(gl, "shadeRimLight").as_ref(), shade_rim_light.color[0], shade_rim_light.color[1], shade_rim_light.color[2], if is_removed(TOON_LIGHT_FEATURE_SHADE_RIM) { 0.0 } else { shade_rim_light.power });
			// 빛 색 쓰기는 0 ~ 1 몫이다. (참 거짓은 1 과 0, 셰이더가 mix 로 섞는다)
			let light_color_usage = light_response.get_light_color_usage_amount();
			gl.uniform_4_f64(program.get_uniform_location(gl, "lightColorUsage").as_ref(), light_color_usage.base, light_color_usage.shade, light_color_usage.highlight, light_color_usage.rim);
			gl.uniform_3_f64(program.get_uniform_location(gl, "lightColorUsageExtra").as_ref(), light_color_usage.shade_rim, light_color_usage.matcap, light_color_usage.angel_ring);
			gl.uniform_3_f64(program.get_uniform_location(gl, "specularLight").as_ref(), if is_removed(TOON_LIGHT_FEATURE_SPECULAR) { 0.0 } else { specular.strength }, specular.exponent, specular.feather);
			gl.uniform_3_f64(program.get_uniform_location(gl, "specularColor").as_ref(), specular.color[0], specular.color[1], specular.color[2]);
			gl.uniform_1_f64(program.get_uniform_location(gl, "energyNormalized").as_ref(), if light_response.get_light_model().is_energy_normalized { 1.0 } else { 0.0 });
			gl.uniform_1_f64(program.get_uniform_location(gl, "lightIntensityLimit").as_ref(), if light_response.is_light_intensity_limited() && !is_removed(TOON_LIGHT_FEATURE_INTENSITY_LIMIT) { 1.0 } else { 0.0 });
			gl.uniform_1_i32(program.get_uniform_location(gl, "shadeStopCount").as_ref(), if is_removed(TOON_LIGHT_FEATURE_SHADE_STOPS) { 0 } else { shade_stop_count as i32 });
			gl.uniform_1_f32_slice(program.get_uniform_location(gl, "shadeStopPositions").as_ref(), &shade_position_values);
			gl.uniform_1_f32_slice(program.get_uniform_location(gl, "shadeStopFeathers").as_ref(), &shade_feather_values);
			gl.uniform_3_f32_slice(program.get_uniform_location(gl, "shadeStopColors").as_ref(), &shade_color_values);
			gl.uniform_1_f64(program.get_uniform_location(gl, "shadeHalfLambert").as_ref(), if shade_ramp.is_half_lambert { 1.0 } else { 0.0 });
			gl.uniform_1_f64(program.get_uniform_location(gl, "rampTextureEnabled").as_ref(), if light_response.get_ramp_texture().is_some() && !is_removed(TOON_LIGHT_FEATURE_RAMP_TEXTURE) { 1.0 } else { 0.0 });
			// 여러 줄 램프와 반사 램프는 그 갈래를 켠 몸만 기본 블록 유니폼으로 올린다. (재질 블록에 빈 칸이 없어서다, 원본과 같은 자리)
			if entry.light_feature_mask & TOON_LIGHT_FEATURE_RAMP_ROWS != 0 {
				let ramp_texture_options = light_response.get_ramp_texture_options();
				let row_count = ramp_texture_options.row_count as f64;
				gl.uniform_2_f64(program.get_uniform_location(gl, "rampTextureRows").as_ref(), row_count, if ramp_texture_options.has_specular_rows { row_count * 2.0 } else { row_count });
			}
			if entry.light_feature_mask & TOON_LIGHT_FEATURE_SPECULAR_RAMP != 0 {
				let specular_ramp = light_response.get_specular_ramp();
				let specular_stop_count = specular_ramp.positions.len().min(TOON_MAXIMUM_SPECULAR_RAMP_STEPS);
				let mut specular_position_values = [0.0f32; TOON_MAXIMUM_SPECULAR_RAMP_STEPS];
				let mut specular_feather_values = [0.0f32; TOON_MAXIMUM_SPECULAR_RAMP_STEPS];
				let mut specular_color_values = [0.0f32; TOON_MAXIMUM_SPECULAR_RAMP_STEPS * 3];
				for stop_index in 0..specular_stop_count {
					specular_position_values[stop_index] = specular_ramp.positions[stop_index] as f32;
					specular_feather_values[stop_index] = specular_ramp.feathers[stop_index] as f32;
					specular_color_values[stop_index * 3..stop_index * 3 + 3].copy_from_slice(&specular_ramp.colors[stop_index].map(|value| value as f32));
				}
				gl.uniform_1_i32(program.get_uniform_location(gl, "specularStopCount").as_ref(), specular_stop_count as i32);
				gl.uniform_1_f32_slice(program.get_uniform_location(gl, "specularStopPositions").as_ref(), &specular_position_values);
				gl.uniform_1_f32_slice(program.get_uniform_location(gl, "specularStopFeathers").as_ref(), &specular_feather_values);
				gl.uniform_3_f32_slice(program.get_uniform_location(gl, "specularStopColors").as_ref(), &specular_color_values);
			}
			// 림 들기와 림 그늘과 역광도 그 갈래를 켠 몸만 올린다. (품질 덜기가 지운 갈래는 세기와 색 0)
			if entry.light_feature_mask & TOON_LIGHT_FEATURE_RIM_LIFT != 0 {
				gl.uniform_1_f64(program.get_uniform_location(gl, "rimLift").as_ref(), if is_removed(TOON_LIGHT_FEATURE_RIM_LIFT) { 0.0 } else { light_response.get_rim_lift() });
			}
			if entry.light_feature_mask & TOON_LIGHT_FEATURE_RIM_SHADE != 0 {
				let rim_shade = light_response.get_rim_shade();
				gl.uniform_4_f64(program.get_uniform_location(gl, "rimShadeColor").as_ref(), rim_shade.color[0], rim_shade.color[1], rim_shade.color[2], if is_removed(TOON_LIGHT_FEATURE_RIM_SHADE) { 0.0 } else { rim_shade.strength });
				gl.uniform_4_f64(program.get_uniform_location(gl, "rimShadeShape").as_ref(), rim_shade.border, rim_shade.feather, rim_shade.fresnel_power, rim_shade.normal_strength);
			}
			if entry.light_feature_mask & TOON_LIGHT_FEATURE_BACKLIGHT != 0 {
				let backlight = light_response.get_backlight();
				let backlight_color_scale = if is_removed(TOON_LIGHT_FEATURE_BACKLIGHT) { 0.0 } else { 1.0 };
				gl.uniform_3_f64(program.get_uniform_location(gl, "backlightColor").as_ref(), backlight.color[0] * backlight_color_scale, backlight.color[1] * backlight_color_scale, backlight.color[2] * backlight_color_scale);
				gl.uniform_4_f64(program.get_uniform_location(gl, "backlightShape").as_ref(), backlight.border, backlight.feather, backlight.directivity, backlight.view_influence);
				gl.uniform_2_f64(program.get_uniform_location(gl, "backlightOptions").as_ref(), if backlight.receives_shadow { 1.0 } else { 0.0 }, if backlight.is_backface_disabled { 1.0 } else { 0.0 });
			}
		}
	}

	//==============================================================================
	/// 그리기마다의 공용 유니폼 올리기. (모형 행렬, 뼈대, 인스턴싱 0 아님, 1 인스턴스 행렬과 틴트, 2 인스턴스 틴트만, 스킨 모형의 드로어블이면 모형마다의 뼈 행렬 버퍼)
	//==============================================================================
	#[allow(clippy::too_many_arguments)]
	fn upload_draw_uniforms(&self, gl: &crate::GlContext, program: &ShaderProgram, model_matrix: &Matrix4, is_skinned: bool, instanced_mode: f64, joint_matrices: Option<&[f32]>, instance_origin: Option<[f64; 3]>, is_skinned_drawable: bool, instance_buffer: Option<&ToonInstanceBuffer>) {
		self.write_uniform_matrix4(gl, program, "modelMatrix", &model_matrix.elements);
		// 행렬 조각이 있는 꼴의 값. (엔진의 뿌리기)
		if let Some(instance_buffer) = instance_buffer.filter(|instance_buffer| !instance_buffer.uniform_values.is_empty()) {
			upload_instance_values(gl, program, &instance_buffer.uniform_values);
		}
		self.write_uniform_floats(gl, program, "instanced", 1, [instanced_mode, 0.0, 0.0, 0.0]);
		// 인스턴스 행렬 길의 옮김. (0 아닌 값을 쓴 적이 없으면 건드리지 않아 예전과 같은 GL 부름)
		if instanced_mode == 1.0 {
			if let Some(instance_origin) = instance_origin {
				self.write_uniform_floats(gl, program, "instanceOrigin", 3, [instance_origin[0], instance_origin[1], instance_origin[2], 0.0]);
				self.is_instance_origin_written.set(true);
			}
			else if self.is_instance_origin_written.get() {
				self.write_uniform_floats(gl, program, "instanceOrigin", 3, [0.0; 4]);
			}
		}
		self.write_uniform_floats(gl, program, "skinned", 1, [if is_skinned { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0]);
		if let (true, Some(joint_matrices)) = (is_skinned, joint_matrices) {
			if is_skinned_drawable {
				self.renderer.upload_drawable_joint_matrices(gl, joint_matrices);
			}
			else {
				self.renderer.upload_joint_matrices(gl, joint_matrices);
			}
		}
	}

	//==============================================================================
	/// 모프 유니폼 올리기와 텍스처 묶기. (모프 칸 프로그램을 쓴 뒤, morph 가 None 이면 타깃 수 0 으로 모프를 끈다)
	/// - 가중치는 vec4 배열로 올린다. (float 배열은 원소마다 한 칸이라 96 칸, 넷씩 묶으면 24 칸, 엔진 SkinnedModelRenderer 와 같다) 앞에 올린 값과 같으면 다시 올리지 않는다.
	//==============================================================================
	fn upload_morph_uniforms(&self, gl: &crate::GlContext, program: &ShaderProgram, morph: Option<&ToonMorphTexture>, morph_weights: &[f32]) {
		// 샘플러는 모프를 끄는 그리기에도 모프 유닛을 가리킨다. (기본 유닛 0 에는 비교 깊이 텍스처가 묶여 있어 실수 샘플러가 가리키면 WebGL 이 그리기를 거부한다)
		self.write_uniform_1i(gl, program, "morphTexture", MORPH_TEXTURE_UNIT as i32);
		let target_count = morph.map_or(0, |morph| morph.target_count);
		self.write_uniform_1i(gl, program, "morphTargetCount", target_count as i32);
		let Some(morph) = morph else {
			return;
		};
		if target_count == 0 {
			return;
		}
		self.write_uniform_1i(gl, program, "morphRowsPerTarget", morph.rows_per_target as i32);
		self.write_uniform_1i(gl, program, "morphTextureWidth", morph.texture_width as i32);
		self.write_uniform_1i(gl, program, "morphFirstVertex", morph.first_vertex as i32);
		self.write_uniform_1i(gl, program, "morphVertexCount", morph.vertex_count as i32);
		let mut morph_weight_values = [0.0f32; MORPH_WEIGHT_VECTOR_COUNT * 4];
		for (index, value) in morph_weight_values.iter_mut().enumerate().take(target_count.min(morph_weights.len())) {
			*value = morph_weights[index];
		}
		self.with_uniform_slot(gl, program, "morphWeights[0]", |slot, uniform_serial| {
			let Some(location) = slot.location.as_ref() else {
				return;
			};
			if slot.serial == uniform_serial && slot.values.len() == morph_weight_values.len() && slot.values.iter().zip(morph_weight_values.iter()).all(|(&value, &weight)| value == weight as f64) {
				return;
			}
			slot.values.clear();
			slot.values.extend(morph_weight_values.iter().map(|weight| *weight as f64));
			slot.serial = uniform_serial;
			unsafe {
				gl.uniform_4_f32_slice(Some(location), &morph_weight_values);
			}
		});
		ToonRenderer::bind_texture_2d(gl, MORPH_TEXTURE_UNIT, morph.texture);
	}

	//==============================================================================
	/// 텍스처 유닛에 묶기. (없으면 흰 텍스처)
	//==============================================================================
	fn bind_texture_unit(&self, gl: &crate::GlContext, unit: u32, texture: Option<GlTexture>) {
		ToonRenderer::bind_texture_2d(gl, unit, self.read_bound_texture(texture));
	}

	//==============================================================================
	/// 유닛에 묶을 텍스처 읽기. (없으면 흰 텍스처, 밉 스트리밍을 맡긴 것이면 지금 걸 것)
	//==============================================================================
	#[inline]
	fn read_bound_texture(&self, texture: Option<GlTexture>) -> GlTexture {
		texture.map_or(self.white_texture, |texture| self.renderer.texture_streaming.resolve_texture(texture))
	}

	//==============================================================================
	/// 유닛 여럿에 2D 텍스처 묶기. (bind_texture_2d 를 목록의 차례로 부르는 것과 같다, 유닛은 겹치지 않는다)
	//==============================================================================
	fn bind_texture_list(gl: &crate::GlContext, binding_list: &[(u32, Option<GlTexture>)]) {
		let mut unbound_mask = crate::core::glstatecache::read_unbound_texture_mask(gl, binding_list);
		while unbound_mask != 0 {
			let (unit, texture) = binding_list[unbound_mask.trailing_zeros() as usize];
			unbound_mask &= unbound_mask - 1;
			unsafe {
				if !crate::core::glstatecache::is_active_texture(gl, glow::TEXTURE0 + unit) {
					crate::core::glstatecache::active_texture(gl, glow::TEXTURE0 + unit);
				}
				crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, texture);
			}
		}
	}

	//==============================================================================
	/// 텍스처 유닛에 2D 텍스처 묶기. (원본 bindTexture2D, 상태 캐시가 이미 묶였다고 기억하면 건너뛰고, 유닛도 다를 때만 고른다)
	//==============================================================================
	fn bind_texture_2d(gl: &crate::GlContext, unit: u32, texture: GlTexture) {
		let texture_unit = glow::TEXTURE0 + unit;
		if crate::core::glstatecache::is_texture_bound(gl, texture_unit, glow::TEXTURE_2D, Some(texture)) {
			return;
		}
		unsafe {
			if !crate::core::glstatecache::is_active_texture(gl, texture_unit) {
				crate::core::glstatecache::active_texture(gl, texture_unit);
			}
			crate::core::glstatecache::bind_texture(gl, glow::TEXTURE_2D, Some(texture));
		}
	}

	//==============================================================================
	/// 앞면 감김 방향 걸기. (원본 applyFrontFace, 상태 캐시가 같은 값이라고 기억하면 건너뛴다, 부르는 쪽의 상태로 그리는 패스면 건드리지 않는다)
	//==============================================================================
	fn apply_front_face(&self, gl: &crate::GlContext, mode: u32) {
		if self.direct_pass.is_none() && !crate::core::glstatecache::is_front_face(gl, mode) {
			unsafe {
				crate::core::glstatecache::front_face(gl, mode);
			}
		}
	}

	//==============================================================================
	/// 가릴 면 걸기. (원본 applyCullFace, 상태 캐시가 같은 값이라고 기억하면 건너뛴다, 부르는 쪽의 상태로 그리는 패스면 건드리지 않는다)
	//==============================================================================
	fn apply_cull_face(&self, gl: &crate::GlContext, mode: u32) {
		if self.direct_pass.is_none() && !crate::core::glstatecache::is_cull_face(gl, mode) {
			unsafe {
				crate::core::glstatecache::cull_face(gl, mode);
			}
		}
	}

	//==============================================================================
	/// 버텍스 어레이 묶기. (원본 applyVertexArray, 상태 캐시가 같은 것이라고 기억하면 건너뛴다)
	//==============================================================================
	fn apply_vertex_array(gl: &crate::GlContext, vertex_array: GlVertexArray) {
		if !crate::core::glstatecache::is_vertex_array_bound(gl, Some(vertex_array)) {
			gl.set_device_vertex_input(Some(vertex_array));
		}
	}

	//==============================================================================
	/// 유니폼 값 기억하며 올리기. (원본 readUniformSlot, 프로그램마다 이름별로 마지막에 올린 값을 기억해 같은 값이면 GL 에 다시 올리지 않는다)
	/// - 유니폼 값은 프로그램에 남으므로 프로그램이 같은 동안 같은 값은 다시 올릴 필요가 없다. (three.js 의 WebGLUniforms 캐시와 같은 꼴)
	/// - 렌더러 밖의 코드가 같은 유니폼을 바꿨을 수 있는 때는 기억을 잊는다:
	///   프레임과 그림자 판의 시작, apply_frame_state(단계 콜백과 화면 공간 바깥선 뒤), 상태 되돌리기, 그 프로그램의 on_before_draw 를 부른 뒤.
	/// - 값은 주어진 수 그대로 견준다. (0 과 -0 도 가른다, NaN 은 늘 다시 올린다) 셰이더에서 빠진 유니폼(위치 None)은 올리지 않는다.
	//==============================================================================
	fn with_uniform_slot<R>(&self, gl: &crate::GlContext, program: &ShaderProgram, uniform_name: &str, callback: impl FnOnce(&mut ToonUniformSlot, u64) -> R) -> R {
		let mut uniform_slot_table = self.uniform_slot_table.borrow_mut();
		let slot_table = uniform_slot_table.entry(program.get_program()).or_default();
		let uniform_serial = self.uniform_serial.get();
		if let Some(slot) = slot_table.get_mut(uniform_name) {
			return callback(slot, uniform_serial);
		}
		let slot = slot_table.entry(uniform_name.to_string()).or_insert(ToonUniformSlot { location: program.get_uniform_location(gl, uniform_name), serial: 0, values: Vec::new() });
		callback(slot, uniform_serial)
	}

	//==============================================================================
	/// 모든 프로그램의 기억한 유니폼 값 잊기. (원본 forgetAllUniformValues, 다음 그리기가 모두 다시 올린다)
	//==============================================================================
	pub(crate) fn forget_all_uniform_values(&self) {
		self.uniform_serial.set(self.uniform_serial.get() + 1);
		self.renderer.forget_all_uniform_values();
		self.outline_blocks.borrow_mut().bound_serial = 0;
		self.environment_block_buffer.forget_binding();
		self.point_light_list.borrow_mut().forget_binding();
		self.bound_reflection_probe_texture.set(None);
	}

	//==============================================================================
	/// 프로브를 찍는 프레임 시작. (원본 beginCaptureFrame, ProbeCaptureTarget 이 판을 묶고 비운 뒤 부른다, 선형 HDR 색으로, 모서리 어둠과 화면 사각형 없이)
	/// - 카메라 상대 렌더링이면 찍는 자리가 렌더 원점이다.
	/// - 뒷면 패스는 앞면과 뒷면을 뒤집어 그리고, 앞서 찍은 깊이보다 가까운 것만 칠하며, 하늘과 바깥선 껍데기와 비치는 것을 그리지 않는다.
	//==============================================================================
	pub(crate) fn begin_capture_frame(&mut self, gl: &crate::GlContext, view: &ProbeCaptureView) {
		self.capture_state = Some(ProbeCaptureState { is_hdr_output: self.is_hdr_output, ambient_occlusion_input: self.ambient_occlusion_input.take(), screen_rect: self.renderer.get_screen_rect() });
		self.set_hdr_output(true);
		self.renderer.clear_screen_rect();
		self.is_backface_capture = view.is_backface;
		if self.renderer.is_camera_relative_rendering() {
			self.begin_frame_with_render_origin(gl, &view.create_relative_view_projection_matrix(), Some(view.position));
		}
		else {
			self.begin_frame(gl, &view.view_projection_matrix);
		}
		self.apply_backface_depth(gl);
		if view.is_backface {
			self.renderer.is_frame_mirrored = !self.renderer.is_frame_mirrored;
		}
	}

	//==============================================================================
	/// 프로브를 찍는 프레임 끝. (바꾼 값을 되돌린다)
	//==============================================================================
	pub(crate) fn end_capture_frame(&mut self, gl: &crate::GlContext) {
		self.is_backface_capture = false;
		self.end_frame(gl);
		unsafe {
			crate::core::glstatecache::depth_func(gl, glow::LEQUAL);
		}
		if let Some(capture_state) = self.capture_state.take() {
			self.set_hdr_output(capture_state.is_hdr_output);
			self.ambient_occlusion_input = capture_state.ambient_occlusion_input;
			if let Some(screen_rect) = capture_state.screen_rect {
				self.renderer.set_screen_rect(screen_rect.position.x, screen_rect.position.y, screen_rect.size.x, screen_rect.size.y);
			}
		}
	}

	//==============================================================================
	/// 프로브를 찍는 프레임 안인지. (그리기 줄이 화면의 것(바깥선)을 건너뛴다)
	//==============================================================================
	pub(crate) fn is_capture_frame(&self) -> bool {
		self.capture_state.is_some()
	}

	//==============================================================================
	/// 막힌 프로브를 가리려고 뒷면만 그리는 프레임인지.
	//==============================================================================
	pub(crate) fn is_backface_capture(&self) -> bool {
		self.is_backface_capture
	}

	//==============================================================================
	/// 배경 하늘을 그릴지. (원본 isSkyVisible, 기본 빛 묶음의 장면 빛이 하늘을 보이게 했고 환경맵이 있으면)
	///
	/// # 돌려줌
	/// 그리면 true. (LightEnvironment::set_sky_visible)
	//==============================================================================
	pub fn is_sky_visible(&self) -> bool {
		let light_environment = self.light_set.get_light_environment();
		light_environment.is_sky_visible() && light_environment.get_environment_map().is_some_and(|environment_map| environment_map.get_spherical_harmonics().is_some())
	}

	//==============================================================================
	/// 배경 하늘 그리기. (원본 drawSky, begin_frame 과 end_frame 사이, 불투명한 것을 다 그린 뒤 비치는 것 앞에 부른다, 그림자 패스에서는 그리지 않는다)
	/// - 기본 빛 묶음의 장면 빛이 받은 환경맵을 가장 먼 깊이로 그린다. 보이게 하지 않았으면(LightEnvironment::set_sky_visible) 아무것도 하지 않는다.
	/// - DrawQueue3D 는 불투명한 몸과 단계 AfterOpaque 뒤, 재질 추가 패스(툰 바깥선 껍데기)와 화면 공간 바깥선 앞에 저절로 부른다.
	///
	/// # 인자
	/// - `gl`: GL 컨텍스트.
	///
	/// # 예제
	/// 바로 그리는 프레임에 배경 하늘 깔기
	/// ```rust,no_run
	/// use vanilla::{GlContext, Matrix4, ToonRenderer};
	///
	/// fn draw(gl: &GlContext, renderer: &mut ToonRenderer, view_matrix: &Matrix4, projection_matrix: &Matrix4) {
	/// 	renderer.begin_frame_with_matrices(gl, view_matrix, projection_matrix);
	/// 	renderer.draw_sky(gl);
	/// 	renderer.end_frame(gl);
	/// }
	/// ```
	//==============================================================================
	pub fn draw_sky(&mut self, gl: &crate::GlContext) {
		if self.renderer.is_shadow_pass || self.is_backface_capture || !self.is_sky_visible() {
			return;
		}
		if self.sky_renderer.borrow().is_none() {
			match SkyRenderer::new(gl, self.renderer.color_space) {
				Ok(sky_renderer) => {
					*self.sky_renderer.borrow_mut() = Some(sky_renderer);
				}
				Err(error) => {
					eprintln!("[ToonRenderer] 배경 하늘을 그리지 못한다. {}", error);
					return;
				}
			}
		}
		self.upload_frame_block(gl);
		let is_drawn = self.sky_renderer.borrow_mut().as_mut().is_some_and(|sky_renderer| sky_renderer.draw(gl, self.light_set.get_light_environment()));
		self.forget_all_uniform_values();
		if is_drawn {
			self.renderer.frame_statistics.draw_call_count += 1;
		}
	}

	//==============================================================================
	/// 한 프로그램의 기억한 유니폼 값 잊기. (원본 forgetUniformValues, on_before_draw 뒤)
	//==============================================================================
	fn forget_uniform_values(&self, program: &ShaderProgram) {
		if let Some(slot_table) = self.uniform_slot_table.borrow_mut().get_mut(&program.get_program()) {
			for slot in slot_table.values_mut() {
				slot.serial = 0;
			}
		}
	}

	//==============================================================================
	/// float 유니폼 하나 올리기. (원본 writeUniformFloats, uniform1f ~ uniform4f, 같은 값이면 건너뛴다)
	//==============================================================================
	fn write_uniform_floats(&self, gl: &crate::GlContext, program: &ShaderProgram, uniform_name: &str, component_count: usize, values: [f64; 4]) {
		self.with_uniform_slot(gl, program, uniform_name, |slot, uniform_serial| {
			let Some(location) = slot.location.as_ref() else {
				return;
			};
			if slot.serial == uniform_serial && slot.values.len() == 4 && (0..4).all(|index| is_same_number(slot.values[index], values[index])) {
				return;
			}
			slot.values.clear();
			slot.values.extend_from_slice(&values);
			slot.serial = uniform_serial;
			unsafe {
				match component_count {
					1 => gl.uniform_1_f64(Some(location), values[0]),
					2 => gl.uniform_2_f64(Some(location), values[0], values[1]),
					3 => gl.uniform_3_f64(Some(location), values[0], values[1], values[2]),
					_ => gl.uniform_4_f64(Some(location), values[0], values[1], values[2], values[3]),
				}
			}
		});
	}

	//==============================================================================
	/// int 유니폼 하나 올리기. (원본 writeUniform1i, 같은 값이면 건너뛴다)
	//==============================================================================
	fn write_uniform_1i(&self, gl: &crate::GlContext, program: &ShaderProgram, uniform_name: &str, value: i32) {
		self.with_uniform_slot(gl, program, uniform_name, |slot, uniform_serial| {
			let Some(location) = slot.location.as_ref() else {
				return;
			};
			if slot.serial == uniform_serial && slot.values.len() == 1 && slot.values[0] == value as f64 {
				return;
			}
			slot.values.clear();
			slot.values.push(value as f64);
			slot.serial = uniform_serial;
			unsafe {
				gl.uniform_1_i32(Some(location), value);
			}
		});
	}

	//==============================================================================
	/// mat4 유니폼이나 그 배열 올리기. (원본 writeUniformMatrix4, uniformMatrix4fv, 전치 없음, 같은 값이면 건너뛴다)
	//==============================================================================
	fn write_uniform_matrix4(&self, gl: &crate::GlContext, program: &ShaderProgram, uniform_name: &str, elements: &[f32]) {
		self.with_uniform_slot(gl, program, uniform_name, |slot, uniform_serial| {
			let Some(location) = slot.location.as_ref() else {
				return;
			};
			if slot.serial == uniform_serial && slot.values.len() == elements.len() && slot.values.iter().zip(elements).all(|(&value, &element)| is_same_number(value, element as f64)) {
				return;
			}
			slot.values.clear();
			slot.values.extend(elements.iter().map(|&element| element as f64));
			slot.serial = uniform_serial;
			unsafe {
				gl.uniform_matrix_4_f32_slice(Some(location), false, elements);
			}
		});
	}

	//==============================================================================
	/// 꼴의 재질 블록 읽기. (원본 readMaterialBlock, 값이 같은 꼴은 같은 블록이고 번호도 같다, 그리기 줄이 정렬과 자동 인스턴싱의 열쇠로 쓴다)
	///
	/// # 돌려줌
	/// 블록의 자리와 번호. (번호는 지을 때마다 새로 주고 0 은 없음, 한도에서 내보낸 자리에 새 값이 와도 다른 번호)
	//==============================================================================
	pub(crate) fn read_material_block(&self, gl: &crate::GlContext, options: &ToonDrawOptions) -> (usize, u64) {
		let block_index = self.renderer.read_material_block_index(gl, |values| write_draw_material_block_values(values, options));
		(block_index, self.renderer.read_material_block_serial(block_index))
	}

	//==============================================================================
	/// 다음 그리기 하나의 재질 블록 알려 주기. (그리기 줄이 정렬하며 같은 툰 꼴로 read_material_block 을 부른 것, 그 사이 내보냈으면 그리기가 다시 찾는다)
	//==============================================================================
	pub(crate) fn set_known_material_block(&mut self, material_block: Option<(usize, u64)>) {
		self.known_material_block = material_block;
	}

	//==============================================================================
	/// 알려 받은 재질 블록이 아직 그 블록이면 그 자리. (아니면 None)
	//==============================================================================
	fn find_known_material_block(&self, material_block: Option<(usize, u64)>) -> Option<usize> {
		material_block.filter(|(block_index, serial)| self.renderer.has_material_block(*block_index, *serial)).map(|(block_index, _)| block_index)
	}

	//==============================================================================
	/// 모형 하나의 몸만 그리기. (원본 drawMeshBody, 거르지 않고 그린 수만 센다, 그리기 줄이 화면 밖을 걸러낸 뒤 부른다)
	//==============================================================================
	pub(crate) fn draw_mesh_body(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, model_matrix: &Matrix4, options: &ToonDrawOptions) {
		self.renderer.frame_statistics.drawn_object_count += 1;
		self.draw_bounds = DrawBounds::Model;
		let model_matrix = self.read_shifted_model_matrix(model_matrix, options.world_offset);
		self.draw_with_count(gl, mesh, &model_matrix, 0, options, None, DRAW_PART_BODY, None);
	}

	//==============================================================================
	/// 같은 모형과 꼴의 여럿을 인스턴스 그리기 한 번으로. (원본 drawMeshBatch, 그리기 줄의 자동 인스턴싱, 유니티 GPU 인스턴싱과 언리얼 auto-instancing 꼴, 거른 뒤 부른다)
	/// - 행렬을 묶음 자리의 인스턴스 버퍼에 담고 draw_elements_instanced 하나로 그린다. 틴트는 1, 빛남은 0 이라 그리기마다 그린 것과 화면이 같다. (행렬은 아핀)
	/// - 묶음 자리(slot_index)는 그리기 줄이 프레임마다 같은 차례로 준다. 자리의 값이 앞과 같으면 다시 올리지 않는다. (몸과 바깥선 껍데기가 같은 자리, 움직이지 않는 것은 올림 없음)
	/// - 감기는 첫 행렬로 가린다. (그리기 줄이 감기가 같은 것만 묶는다)
	///
	/// # 인자
	/// - `model_matrices`: 모형 행렬 목록. (모두 그린다)
	/// - `options`: 모두에 같은 그리기 꼴. (is_same_batch_state 로 견준 것)
	/// - `parts`: 그릴 것. (DRAW_PART_OUTLINE, DRAW_PART_BODY, DRAW_PART_ALL, 그림자 패스면 깊이)
	/// - `slot_index`: 묶음 자리 번호. (그림자 패스는 따로 센다)
	//==============================================================================
	pub(crate) fn draw_mesh_batch(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, model_matrices: &[Matrix4], options: &ToonDrawOptions, parts: u32, slot_index: usize) {
		if model_matrices.is_empty() {
			return;
		}
		let count = model_matrices.len();
		let float_count = count * TOON_INSTANCE_FLOAT_COUNT;
		let mut instance_data = std::mem::take(&mut *self.batch_data.borrow_mut());
		instance_data.clear();
		for model_matrix in model_matrices {
			let model_matrix = self.read_shifted_model_matrix(model_matrix, options.world_offset);
			let offset = instance_data.len();
			instance_data.extend_from_slice(&model_matrix.elements);
			instance_data[offset + 3] = 0.0;
			instance_data[offset + 7] = 0.0;
			instance_data[offset + 11] = 0.0;
			instance_data[offset + 15] = 1.0;
			instance_data.extend_from_slice(&[1.0; 4]);
		}
		if parts & DRAW_PART_BODY != 0 {
			self.renderer.frame_statistics.drawn_object_count += count as u32;
		}
		if let Some(drawable_input) = &mesh.drawable_input {
			drawable_input.reserve_instances(gl, count);
		}
		let vertex_arrays = {
			let slot_list_cell = if self.renderer.is_shadow_pass { &self.shadow_batch_slots } else { &self.batch_slots };
			let mut slot_list = slot_list_cell.borrow_mut();
			while slot_list.len() <= slot_index {
				let Ok(buffer) = gl.create_device_buffer(&BufferDescriptor::new_empty("BatchInstances", BufferKind::Vertex, BufferUpdate::EveryFrame, 0)) else {
					self.batch_data.replace(instance_data);
					return;
				};
				slot_list.push(BatchSlot { buffer, values: Vec::new(), count: 0, serial: 0, vertex_arrays: Vec::new() });
			}
			let slot = &mut slot_list[slot_index];
			// 같은 값이면 올리지 않는다. (비트로 견주지 않고 값으로, 원본 isSameNumber 와 같이 0 과 -0 은 같고 NaN 은 같은 것으로)
			let is_same = slot.count == count && slot.values.len() >= float_count && slot.values[..float_count].iter().zip(instance_data.iter()).all(|(value, other)| value == other || (value.is_nan() && other.is_nan()));
			if !is_same {
				slot.values.clear();
				slot.values.extend_from_slice(&instance_data);
				slot.count = count;
				slot.serial += 1;
				#[cfg(test)]
				count_upload(0);
				gl.write_device_buffer(slot.buffer, 0, float_slice_to_bytes(&instance_data), true);
			}
			let found = slot.vertex_arrays.iter().find(|entry| entry.mesh_id == mesh.mesh_id).map(|entry| (entry.body, entry.outline));
			match found {
				Some(vertex_arrays) => {
					vertex_arrays
				}
				None => {
					if slot.vertex_arrays.len() >= BATCH_SLOT_MESH_LIMIT {
						for vertex_arrays in slot.vertex_arrays.drain(..) {
							vertex_arrays.destroy(gl);
						}
					}
					let buffer = slot.buffer;
					let Some(vertex_arrays) = ToonRenderer::create_batch_vertex_arrays(gl, mesh, buffer) else {
						self.batch_data.replace(instance_data);
						return;
					};
					slot.vertex_arrays.push(BatchVertexArrays { mesh_id: mesh.mesh_id, body: vertex_arrays.0, outline: vertex_arrays.1, point_lights: None });
					vertex_arrays
				}
			}
		};
		let first_matrix = self.read_shifted_model_matrix(&model_matrices[0], options.world_offset);
		self.batch_data.replace(instance_data);
		self.draw_bounds = DrawBounds::BatchData;
		self.batch_slot_index = slot_index;
		self.draw_with_count(gl, mesh, &first_matrix, count as i32, options, None, parts, Some(vertex_arrays));
	}

	//==============================================================================
	/// 모형과 묶음 자리의 버퍼를 함께 묶은 버텍스 어레이 짓기. (원본 createBatchVertexArrays, 모형의 버텍스 어레이와 같은 꼴, 인스턴스 어트리뷰트만 자리의 버퍼에서)
	//==============================================================================
	fn create_batch_vertex_arrays(gl: &crate::GlContext, mesh: &ToonMesh, buffer: GlBuffer) -> Option<(GlVertexArray, Option<GlVertexArray>)> {
		Renderer3D::create_mesh_vertex_arrays(gl, mesh, |vertex_input| Renderer3D::add_instance_attributes(vertex_input, buffer))
	}

	//==============================================================================
	/// 묶음 자리 지우기. (버퍼와 버텍스 어레이)
	//==============================================================================
	fn delete_batch_slot(gl: &crate::GlContext, slot: BatchSlot) {
		for vertex_arrays in slot.vertex_arrays {
			vertex_arrays.destroy(gl);
		}
		gl.delete_device_buffer(slot.buffer);
	}

	//==============================================================================
	/// 앞머리 그림자의 한 걸음 시작. (원본 beginHairShadowDraws, 프레임 안에서, 끝은 end_hair_shadow_draws, 그 사이 draw_mesh 형제들은 몸과 바깥선 대신 그 걸음을 그린다)
	//==============================================================================
	pub(crate) fn begin_hair_shadow_draws(&mut self, gl: &crate::GlContext, hair_shadow_draw: HairShadowDraw) {
		self.hair_shadow_draw = Some(hair_shadow_draw);
		if hair_shadow_draw.kind == HairShadowDrawKind::Cast {
			self.renderer.apply_clip_shift(hair_shadow_draw.clip_shift);
			return;
		}
		unsafe {
			crate::core::glstatecache::enable(gl, glow::POLYGON_OFFSET_FILL);
			gl.polygon_offset(HAIR_SHADOW_POLYGON_OFFSET_FACTOR, HAIR_SHADOW_POLYGON_OFFSET_UNITS);
			if hair_shadow_draw.kind == HairShadowDrawKind::Mark {
				crate::core::glstatecache::color_mask(gl, false, false, false, false);
			}
		}
	}

	//==============================================================================
	/// 앞머리 그림자의 한 걸음 끝. (원본 endHairShadowDraws)
	//==============================================================================
	pub(crate) fn end_hair_shadow_draws(&mut self, gl: &crate::GlContext) {
		let Some(hair_shadow_draw) = self.hair_shadow_draw.take() else {
			return;
		};
		if hair_shadow_draw.kind == HairShadowDrawKind::Cast {
			self.renderer.release_clip_shift();
			return;
		}
		unsafe {
			gl.polygon_offset(0.0, 0.0);
			crate::core::glstatecache::disable(gl, glow::POLYGON_OFFSET_FILL);
			if hair_shadow_draw.kind == HairShadowDrawKind::Mark {
				crate::core::glstatecache::color_mask(gl, true, true, true, true);
			}
		}
	}

	//==============================================================================
	/// 앞머리 그림자의 유니폼 올리기. (원본 uploadHairShadowUniforms, 화면 공간 길은 깊이 판과 자리와 색, 메시 길은 밀지 않은 가짜 그림자의 색)
	//==============================================================================
	fn upload_hair_shadow_uniforms(&self, gl: &crate::GlContext, program: &ShaderProgram, hair_shadow_draw: &HairShadowDraw) {
		let color = hair_shadow_draw.color;
		if hair_shadow_draw.kind != HairShadowDrawKind::Cover {
			self.write_uniform_floats(gl, program, "fakeShadowShift", 3, [0.0; 4]);
			self.write_uniform_floats(gl, program, "fakeShadowColor", 3, [color[0], color[1], color[2], 0.0]);
			return;
		}
		self.bind_texture_unit(gl, HAIR_DEPTH_TEXTURE_UNIT, self.hair_shadow_target.borrow().get_depth_texture());
		self.write_uniform_floats(gl, program, "hairShadowColor", 3, [color[0], color[1], color[2], 0.0]);
		self.write_uniform_floats(gl, program, "hairShadowRect", 4, hair_shadow_draw.rect);
		self.write_uniform_floats(gl, program, "hairShadowOffset", 3, [hair_shadow_draw.offset[0], hair_shadow_draw.offset[1], hair_shadow_draw.softness, 0.0]);
	}

	//==============================================================================
	/// 가짜 그림자의 유니폼 올리기. (원본 uploadFakeShadowUniforms, 해가 나아가는 쪽으로 밀 월드 옮김과 색)
	//==============================================================================
	fn upload_fake_shadow_uniforms(&self, gl: &crate::GlContext, program: &ShaderProgram, model_matrix: &Matrix4, options: &ToonDrawOptions) {
		let sun_direction = options.light_set.unwrap_or(&self.light_set).get_sun_direction();
		let world_sun_direction = match read_sun_direction_override(options) {
			Some(direction) => {
				read_sun_override_direction(direction, options.sun_direction_space, options.sun_direction_blend, model_matrix.get_elements(), &self.renderer.view_rotation, sun_direction)
			}
			None => {
				sun_direction
			}
		};
		let shift = read_fake_shadow_shift(options, world_sun_direction);
		let color = if options.fake_shadow_color.iter().all(|value| value.is_finite()) { options.fake_shadow_color } else { FAKE_SHADOW_COLOR };
		self.write_uniform_floats(gl, program, "fakeShadowShift", 3, [shift[0], shift[1], shift[2], 0.0]);
		self.write_uniform_floats(gl, program, "fakeShadowColor", 3, [color[0].max(0.0), color[1].max(0.0), color[2].max(0.0), 0.0]);
	}

	//==============================================================================
	/// 가짜 그림자의 그리기 본체. (원본 drawFakeShadow, 셈은 ToonDrawOptions 의 is_fake_shadow, 그림자 판과 스텐실이 없는 프로브 판에는 그리지 않는다)
	/// - 앞머리 그림자의 걸음도 여기서 그린다. 메시 길은 가짜 그림자 프로그램을 밀지 않고 쓰고(화면에서 미는 것은 프레임의 보기 투영이 한다), 화면 공간 길은 제 프로그램으로 덮는다.
	//==============================================================================
	fn draw_fake_shadow_with_count(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, model_matrix: &Matrix4, instance_count: i32, options: &ToonDrawOptions, instance_buffer: Option<&ToonInstanceBuffer>) {
		if self.renderer.is_shadow_pass || self.capture_state.is_some() {
			return;
		}
		let morph_weights = read_active_morph_weights(mesh, options.morph_weights);
		let lod_fade = read_lod_fade(options.lod_fade);
		let is_lod_faded = lod_fade < 1.0;
		let hair_shadow_draw = self.hair_shadow_draw;
		let is_covering = hair_shadow_draw.is_some_and(|hair_shadow_draw| hair_shadow_draw.kind == HairShadowDrawKind::Cover);
		let shadow_variant = read_fake_shadow_variant(options) | if is_covering { FAKE_SHADOW_VARIANT_HAIR } else { 0 };
		let request = FakeShadowProgramRequest::new(options, mesh, instance_buffer.map(|instance_buffer| &instance_buffer.layout), read_program_slot(morph_weights.is_some(), is_lod_faded), shadow_variant);
		if reachableprogram::is_recording() {
			self.note_fake_shadow(&read_toon_shader(), &request);
		}
		let program_key = self.ensure_fake_shadow(gl, &request);
		if self.read_fake_shadow_program(program_key).is_none() {
			return;
		}
		let (vertex_array, instanced_mode) = match instance_buffer {
			Some(instance_buffer) => {
				let Some((body_vertex_array, _)) = self.read_instance_vertex_arrays(gl, mesh, instance_buffer) else {
					return;
				};
				if !instance_buffer.layout.has_tint() {
					gl.set_device_constant_attribute(INSTANCE_TINT_LOCATION, [1.0; 4]);
				}
				(body_vertex_array, if instance_buffer.layout.has_matrix() { 1.0 } else { 2.0 })
			}
			None => {
				(mesh.body_vertex_array, if instance_count > 0 { 1.0 } else { 0.0 })
			}
		};
		// 영구 인스턴스 버퍼의 행렬에 더할 옮김. (인스턴스 행렬 길에서만)
		let instance_origin = if instanced_mode == 1.0 { self.instance_buffer_shift } else { None };
		let body_index_count = mesh.body_index_count as usize;
		let index_start = options.index_start.min(body_index_count);
		let index_count = if options.index_count > 0 { options.index_count.min(body_index_count - index_start) } else { body_index_count - index_start };
		let is_mirrored_draw = options.is_mirrored.unwrap_or_else(|| is_mirrored_mesh(mesh, model_matrix));
		self.apply_front_face(gl, if is_mirrored_draw != self.renderer.is_frame_mirrored { glow::CW } else { glow::CCW });
		let Some(program) = self.read_fake_shadow_program(program_key) else {
			return;
		};
		program.use_program(gl);
		self.upload_frame_block(gl);
		self.upload_draw_uniforms(gl, program, model_matrix, mesh.is_skinned && options.joint_matrices.is_some(), instanced_mode, options.joint_matrices, instance_origin, mesh.is_skinned_drawable, instance_buffer);
		if let Some(morph_weights) = morph_weights {
			self.upload_morph_uniforms(gl, program, mesh.morph.as_ref(), morph_weights);
		}
		if is_lod_faded {
			self.write_uniform_floats(gl, program, "lodFade", 1, [lod_fade, 0.0, 0.0, 0.0]);
		}
		if shadow_variant & DEPTH_VARIANT_ALPHA_TEST != 0 {
			let block_index = self.renderer.read_material_block_index(gl, |values| write_draw_material_block_values(values, options));
			self.renderer.bind_material_block(gl, block_index);
			match options.mesh_material {
				Some(mesh_material) => {
					self.bind_mesh_textures(gl, program, &self.read_mesh_shader_table(&mesh_material.get_shader()), mesh_material, &[]);
				}
				None => {
					self.bind_texture_unit(gl, BASE_COLOR_TEXTURE_UNIT, options.base_color_texture);
				}
			}
		}
		if shadow_variant & DEPTH_VARIANT_DISSOLVE != 0 {
			self.upload_dissolve_uniforms(gl, program, options);
		}
		if shadow_variant & DEPTH_VARIANT_UV_MOTION != 0 {
			self.upload_uv_motion_uniforms(gl, program, options);
		}
		match hair_shadow_draw.as_ref() {
			Some(hair_shadow_draw) => {
				self.upload_hair_shadow_uniforms(gl, program, hair_shadow_draw);
			}
			None => {
				self.upload_fake_shadow_uniforms(gl, program, model_matrix, options);
			}
		}
		if let Some(on_before_draw) = options.on_before_draw {
			// 확장 콜백에는 몸 그리기처럼 유닛 0 을 고른 채 넘긴다.
			Renderer3D::apply_active_texture(gl, glow::TEXTURE0);
			on_before_draw(program, gl, if is_covering { ToonProgramKind::HairShadow } else { ToonProgramKind::FakeShadow });
			self.forget_uniform_values(program);
		}
		// 바탕색에 곱한다. (알파는 그대로)
		unsafe {
			crate::core::glstatecache::enable(gl, glow::BLEND);
			crate::core::glstatecache::blend_func_separate(gl, glow::DST_COLOR, glow::ZERO, glow::ZERO, glow::ONE);
		}
		// 면 버리기는 몸과 같다.
		let cull_mode = read_draw_cull_mode(options);
		self.apply_draw_cull_mode(gl, cull_mode, false);
		ToonRenderer::apply_vertex_array(gl, vertex_array);
		let (stencil_state, depth_compare, is_depth_written) = match hair_shadow_draw.map(|hair_shadow_draw| hair_shadow_draw.kind) {
			None => {
				(read_fake_shadow_stencil_state(options), options.depth_compare.unwrap_or(CompareFunction::Always), options.depth_write == Some(true))
			}
			Some(HairShadowDrawKind::Cast) => {
				(Some(HAIR_SHADOW_CAST_STENCIL), CompareFunction::LessEqual, false)
			}
			Some(_) => {
				(read_hair_shadow_receiver_stencil(options, !is_covering), CompareFunction::LessEqual, false)
			}
		};
		let applied_render_state = self.renderer.apply_draw_render_state(gl, stencil_state, depth_compare, Some(is_depth_written));
		if index_count > 0 {
			draw_triangle_range(gl, mesh.body_index_component_type, index_start, index_count, instance_count);
			crate::core::frameprofiler::count_draw(index_count, instance_count);
		}
		Renderer3D::release_draw_render_state(gl, applied_render_state);
		self.apply_draw_cull_mode(gl, cull_mode, true);
		unsafe {
			crate::core::glstatecache::disable(gl, glow::BLEND);
		}
		self.apply_front_face(gl, glow::CCW);
		if index_count > 0 {
			self.renderer.frame_statistics.draw_call_count += 1;
		}
	}

	//==============================================================================
	/// 그리기 본체. (instance_count 가 0 이면 보통, 아니면 인스턴스로, instance_buffer 가 있으면 그 꼴로)
	//==============================================================================
	fn draw_with_count(&mut self, gl: &crate::GlContext, mesh: &ToonMesh, model_matrix: &Matrix4, instance_count: i32, options: &ToonDrawOptions, instance_buffer: Option<&ToonInstanceBuffer>, parts: u32, batch_vertex_arrays: Option<(GlVertexArray, Option<GlVertexArray>)>) {
		// 그림자만 드리우는 것은 몸과 바깥선이 없다.
		let shadow_only_options;
		let options = if options.is_shadow_only {
			shadow_only_options = resolve_shadow_only_options(*options);
			&shadow_only_options
		}
		else {
			options
		};
		let draw_bounds = self.draw_bounds;
		self.draw_bounds = DrawBounds::Unknown;
		let known_material_block = self.known_material_block.take();
		if self.renderer.texture_streaming.get_texture_count() > 0 {
			let batch_data = self.batch_data.borrow();
			let instance_data: &[f32] = if draw_bounds == DrawBounds::BatchData { &batch_data } else { &self.instance_data };
			self.renderer.set_streamed_draw(draw_bounds, mesh, model_matrix, instance_count, instance_buffer, instance_data, TOON_INSTANCE_FLOAT_COUNT, self.instance_buffer_shift, options.uv_transform);
		}
		// 가짜 그림자는 제 프로그램 하나로 그린다. (몸 프로그램을 짓지 않는다) 앞머리 그림자를 그리는 걸음도 같은 길이다.
		if self.hair_shadow_draw.is_some() || options.is_fake_shadow || parts & DRAW_PART_FAKE_SHADOW != 0 {
			if parts & (DRAW_PART_FAKE_SHADOW | DRAW_PART_BODY) != 0 {
				self.draw_fake_shadow_with_count(gl, mesh, model_matrix, instance_count, &ToonDrawOptions { is_fake_shadow: true, ..*options }, instance_buffer);
			}
			return;
		}
		if let Some(mesh_material) = options.mesh_material {
			// 재질의 그리기 본체도 물체의 자리로 닿는 점광을 고른다.
			self.draw_bounds = draw_bounds;
			self.draw_mesh_material_with_count(gl, mesh, model_matrix, instance_count, options, mesh_material, instance_buffer, parts, batch_vertex_arrays);
			return;
		}
		if self.direct_first_texture.is_none() && self.direct_pass.is_some_and(|direct_pass| !direct_pass.is_depth_only) {
			self.direct_first_texture = Some(Renderer3D::read_first_unit_texture(gl)); // 툰 몸은 유닛 0 에 그림자 깊이를 묶는다. (end_direct_pass 가 되돌린다)
		}
		let instance_layout = instance_buffer.map(|instance_buffer| &instance_buffer.layout);
		// 모프 가중치를 쓰는 그리기는 세 정점 셰이더에 모프를 넣은 칸으로 그린다. (아니면 모프를 넣기 전과 같은 칸)
		let morph_weights = read_active_morph_weights(mesh, options.morph_weights);
		let is_morphed = morph_weights.is_some();
		// LOD 교차 페이드 그리기(꼴의 lod_fade 가 1 보다 작음)는 네 조각 셰이더에 디더를 넣은 칸으로 그린다. (아니면 넣기 전과 같은 칸)
		let lod_fade = read_lod_fade(options.lod_fade);
		let is_lod_faded = lod_fade < 1.0;
		let program_slot = read_program_slot(is_morphed, is_lod_faded);
		if reachableprogram::is_recording() {
			self.note_reachable_solid(options, if options.has_outline { read_outline_feature_mask(options, mesh) } else { 0 }, instance_layout, is_morphed, instance_count > 0);
		}
		if !self.ensure_program_set(gl, options.material, instance_layout, program_slot) {
			return;
		}
		if self.ambient_occlusion_input.is_some() && !self.renderer.is_shadow_pass {
			self.ensure_ambient_occlusion_program(gl, options.material, instance_layout, program_slot);
		}
		// 디졸브를 켠 그리기인지. (몸, 바깥선, 그림자 깊이가 모두 디졸브 갈래를 넣은 프로그램으로)
		let is_dissolved = read_dissolve_amount(options) > 0.0;
		// 그림자 패스의 알파 시험이나 디졸브 그리기는 그 갈래를 넣은 그림자 깊이 프로그램으로. (처음 쓸 때 짓는다)
		let is_alpha_tested_shadow = self.renderer.is_shadow_pass && options.alpha_cutoff > 0.0 && !self.direct_pass.is_some_and(|direct_pass| direct_pass.is_depth_solid);
		let depth_variant = if self.renderer.is_shadow_pass { (if is_alpha_tested_shadow { DEPTH_VARIANT_ALPHA_TEST } else { 0 }) | (if is_dissolved { DEPTH_VARIANT_DISSOLVE } else { 0 }) | (if is_alpha_tested_shadow && read_uv_motion(options).is_some() { DEPTH_VARIANT_UV_MOTION } else { 0 }) } else { 0 };
		self.ensure_depth_variant(gl, options.material, instance_layout, program_slot, depth_variant);
		// 몸은 쓰는 기능 갈래만 남긴 프로그램으로. (비트는 그리기 꼴와 빛 묶음이 정한다)
		// 몸 조각 셰이더 샘플러 한도: 머티리얼 텍스처와 이 그리기가 켠 내장 샘플러를 더해 넘으면 그림자, 바깥선, 몸 모두 건너뛰고 한 번 알린다. (원본 readBodyProgramSet)
		let mut feature_mask = TOON_DRAW_FEATURE_ALL;
		let mut light_feature_mask = TOON_LIGHT_FEATURE_ALL;
		let mut is_ambient_occlusion_drawn = false;
		if options.is_body_drawn {
			// 그리기마다 건 빛 묶음의 장면 빛도 점광 수 한도를 따르게. (바뀜 차례 번호가 같으면 아무것도 안 한다)
			options.light_set.unwrap_or(&self.light_set).get_light_environment().follow_quality_settings();
			(feature_mask, light_feature_mask) = self.read_solid_feature_masks(options, is_morphed, instance_count > 0);
			let set_key = (options.material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), program_slot);
			let is_ambient_occlusion_set = self.ambient_occlusion_input.is_some() && !self.renderer.is_shadow_pass && matches!(self.ambient_occlusion_program_table.get(&set_key), Some(Some(_)));
			match self.read_body_ambient_occlusion(gl, options.material, is_ambient_occlusion_set, feature_mask, light_feature_mask, true) {
				Some(is_ambient_occlusion) => {
					is_ambient_occlusion_drawn = is_ambient_occlusion;
				}
				None => {
					return;
				}
			}
			if !self.renderer.is_shadow_pass && parts & DRAW_PART_BODY != 0 {
				self.ensure_solid_variant(gl, options.material, instance_layout, is_ambient_occlusion_drawn, feature_mask, light_feature_mask);
			}
		}
		let is_skinned = mesh.is_skinned && options.joint_matrices.is_some();
		let is_instanced = instance_count > 0;
		let (body_vertex_array, outline_vertex_array, instanced_mode) = match instance_buffer {
			Some(instance_buffer) => {
				let (body_vertex_array, outline_vertex_array) = match self.read_instance_vertex_arrays(gl, mesh, instance_buffer) {
					Some(vertex_arrays) => {
						vertex_arrays
					}
					None => {
						return;
					}
				};
				if !instance_buffer.layout.has_tint() {
					gl.set_device_constant_attribute(INSTANCE_TINT_LOCATION, [1.0; 4]);
				}
				(body_vertex_array, outline_vertex_array, if instance_buffer.layout.has_matrix() { 1.0 } else { 2.0 })
			}
			None => {
				(mesh.body_vertex_array, mesh.outline_vertex_array, if is_instanced { 1.0 } else { 0.0 })
			}
		};
		// 영구 인스턴스 버퍼의 행렬에 더할 옮김. (인스턴스 행렬 길에서만)
		let instance_origin = if instanced_mode == 1.0 { self.instance_buffer_shift } else { None };
		let (body_vertex_array, outline_vertex_array) = match batch_vertex_arrays {
			Some(batch_vertex_arrays) => {
				batch_vertex_arrays
			}
			None => {
				(body_vertex_array, outline_vertex_array)
			}
		};
		// 바깥선 갈래를 켠 그리기는 그 갈래만 넣은 바깥선 프로그램으로. (꼭짓점 깊이 밀기는 껍데기 깊이 밀기 버퍼가 있는 모형만, 처음 쓸 때 짓는다)
		let outline_feature_mask = if parts & DRAW_PART_OUTLINE != 0 && options.has_outline && !self.is_backface_capture && outline_vertex_array.is_some() { read_outline_feature_mask(options, mesh) } else { 0 };
		if outline_feature_mask != 0 {
			self.ensure_outline_variant(gl, options.material, instance_layout, program_slot, outline_feature_mask);
		}
		let key = (options.material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), program_slot);
		let program_set = match self.program_set_table.get(&key) {
			Some(Some(program_set)) => {
				program_set
			}
			_ => {
				return;
			}
		};
		let body_index_count = mesh.body_index_count as usize;
		let outline_index_count_total = mesh.outline_index_count as usize;
		let index_start = options.index_start.min(body_index_count);
		let index_count = if options.index_count > 0 { options.index_count.min(body_index_count - index_start) } else { body_index_count - index_start };
		let outline_index_start = options.outline_index_start.min(outline_index_count_total);
		let outline_index_count = if options.outline_index_count > 0 { options.outline_index_count.min(outline_index_count_total - outline_index_start) } else { outline_index_count_total - outline_index_start };
		let is_mirrored_draw = options.is_mirrored.unwrap_or_else(|| is_mirrored_mesh(mesh, model_matrix));
		let is_mirrored = is_mirrored_draw != self.renderer.is_frame_mirrored;
		let mut draw_call_count = 0u32;
		let mut draw_elements = |gl: &crate::GlContext, start: usize, count: usize, component_type: u32| {
			if count == 0 {
				return;
			}
			draw_triangle_range(gl, component_type, start, count, instance_count);
			draw_call_count += 1;
			// 프레임 프로파일러의 그리기 수. (삼각형은 인스턴스 수를 곱한다, 꺼져 있으면 깃발 하나만 본다)
			crate::core::frameprofiler::count_draw(count, instance_count);
		};
		self.apply_front_face(gl, if is_mirrored { glow::CW } else { glow::CCW });
		// 몸과 그림자 깊이의 면 버리기. (바깥선 껍데기는 늘 뒷면만)
		let cull_mode = read_draw_cull_mode(options);

		// 그림자 패스. (몸의 깊이만, alpha_cutoff 를 준 그리기는 바탕 텍스처 알파와 틴트 알파로 버리는 알파 시험 그림자 깊이로, 디졸브를 켠 그리기는 녹은 자리를 버리는 깊이로)
		if self.renderer.is_shadow_pass {
			let depth_variant_entry = self.depth_variant_table.get(&(key.0, key.1, key.2, depth_variant));
			let depth_entry = match depth_variant_entry {
				Some(Some(variant_entry)) if depth_variant != 0 => {
					variant_entry
				}
				_ => {
					&program_set.depth
				}
			};
			depth_entry.program.use_program(gl);
			self.upload_frame_block(gl);
			self.upload_draw_uniforms(gl, &depth_entry.program, model_matrix, is_skinned, instanced_mode, options.joint_matrices, instance_origin, mesh.is_skinned_drawable, instance_buffer);
			if let Some(morph_weights) = morph_weights {
				self.upload_morph_uniforms(gl, &depth_entry.program, mesh.morph.as_ref(), morph_weights);
			}
			if is_lod_faded {
				self.write_uniform_floats(gl, &depth_entry.program, "lodFade", 1, [lod_fade, 0.0, 0.0, 0.0]);
			}
			if is_dissolved && matches!(depth_variant_entry, Some(Some(_))) {
				self.upload_dissolve_uniforms(gl, &depth_entry.program, options);
			}
			if depth_variant & DEPTH_VARIANT_UV_MOTION != 0 && matches!(depth_variant_entry, Some(Some(_))) {
				self.upload_uv_motion_uniforms(gl, &depth_entry.program, options);
			}
			if is_alpha_tested_shadow && matches!(depth_variant_entry, Some(Some(_))) {
				// 재질 블록과 바탕 텍스처. (몸과 같은 블록, 같은 유닛)
				let block_index = self.renderer.read_material_block_index(gl, |values| write_material_block_values(values, options));
				self.renderer.bind_material_block(gl, block_index);
				self.bind_texture_unit(gl, BASE_COLOR_TEXTURE_UNIT, options.base_color_texture);
			}
			if let Some(on_before_draw) = options.on_before_draw {
				on_before_draw(&depth_entry.program, gl, ToonProgramKind::Depth);
				self.forget_uniform_values(&depth_entry.program);
			}
			// 면 버리기는 몸과 같다. (양면이면 뒷면도 드리운다, Back 은 패스의 상태 그대로)
			if cull_mode != CullMode::Back {
				self.apply_draw_cull_mode(gl, cull_mode, false);
			}
			ToonRenderer::apply_vertex_array(gl, body_vertex_array);
			draw_elements(gl, index_start, index_count, mesh.body_index_component_type);
			if cull_mode != CullMode::Back {
				self.apply_draw_cull_mode(gl, cull_mode, true);
			}
			self.apply_front_face(gl, glow::CCW);
			self.renderer.frame_statistics.draw_call_count += draw_call_count;
			return;
		}

		// 부르는 쪽의 상태로 그리는 패스는 섞기도 부르는 쪽 것이다.
		let is_transparent = self.direct_pass.is_none() && (options.alpha < 1.0 || options.tint_color[3] < 1.0 || options.blend_mode != ToonBlendMode::Alpha);
		if is_transparent && self.is_backface_capture {
			self.apply_front_face(gl, glow::CCW);
			return;
		}
		let premultiplied_output = if options.blend_mode != ToonBlendMode::Alpha { 1.0 } else { 0.0 };
		unsafe {
			if is_transparent {
				// 알파 칸은 덮은 정도(미리 곱한 알파의 over)로 쌓는다. (원본과 같고, 유니티 Blend SrcAlpha OneMinusSrcAlpha, One OneMinusSrcAlpha 와 같다)
				// 캔버스(알파 없음)에는 색이 같고, 투명하게 비운 판(ToonView3D 렌더 스케일, 투명도 층)에 그려 얹을 때 아래가 맞게 비친다.
				// 더하기는 덮지 않으므로 알파를 바꾸지 않는다.
				crate::core::glstatecache::enable(gl, glow::BLEND);
				match options.blend_mode {
					ToonBlendMode::Additive => {
						crate::core::glstatecache::blend_func_separate(gl, glow::ONE, glow::ONE, glow::ZERO, glow::ONE);
					}
					ToonBlendMode::Premultiplied => {
						crate::core::glstatecache::blend_func(gl, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
					}
					ToonBlendMode::Alpha => {
						crate::core::glstatecache::blend_func_separate(gl, glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
					}
				}
			}
		}

		// 바깥선. (껍데기의 뒷면만)
		if let (true, true, Some(outline_vertex_array)) = (parts & DRAW_PART_OUTLINE != 0, options.has_outline && !self.is_backface_capture, outline_vertex_array) {
			let outline_entry = match self.outline_variant_table.get(&(key.0, key.1, key.2, outline_feature_mask)) {
				Some(Some(entry)) if outline_feature_mask != 0 => {
					entry
				}
				_ => {
					&program_set.outline
				}
			};
			let outline_program = &outline_entry.program;
			outline_program.use_program(gl);
			self.upload_frame_block(gl);
			self.upload_draw_uniforms(gl, outline_program, model_matrix, is_skinned, instanced_mode, options.joint_matrices, instance_origin, mesh.is_skinned_drawable, instance_buffer);
			if let Some(morph_weights) = morph_weights {
				self.upload_morph_uniforms(gl, outline_program, mesh.outline_morph.as_ref(), morph_weights);
			}
			if is_lod_faded {
				self.write_uniform_floats(gl, outline_program, "lodFade", 1, [lod_fade, 0.0, 0.0, 0.0]);
			}
			if is_dissolved {
				self.upload_dissolve_uniforms(gl, outline_program, options);
			}
			if outline_feature_mask & TOON_OUTLINE_FEATURE_UV_MOTION != 0 {
				self.upload_uv_motion_uniforms(gl, outline_program, options);
			}
			// 선 값은 블록 하나로. (몸의 재질 블록과 같은 꼴)
			let outline_color = options.outline_color.unwrap_or(self.outline_color);
			let outline_light_set = options.light_set.unwrap_or(&self.light_set);
			let outline_light_color = read_outline_light_color_with_usage(outline_light_set.get_light_environment().get_sun_color(), outline_light_set.get_light_response().get_light_color_usage_amount().outline);
			{
				let mut outline_blocks = self.outline_blocks.borrow_mut();
				// 바깥선 갈래 칸. (텍스처 좌표 옮김과 틴트는 텍스처나 바탕색 갈래를 쓰는 그리기만 그 값, 아니면 기본값이라 블록이 갈리지 않는다)
				let is_outline_surface_read = read_outline_feature_bits(options) & !TOON_OUTLINE_FEATURE_DISSOLVE != 0;
				let outline_uv_transform = if is_outline_surface_read { options.uv_transform } else { [0.0, 0.0, 1.0, 1.0] };
				let outline_tint_color = if is_outline_surface_read { options.tint_color } else { [1.0; 4] };
				let outline_tint_amount = if is_outline_surface_read { options.tint_amount.map(|tint_amount| tint_amount.clamp(0.0, 1.0)).unwrap_or(-1.0) } else { -1.0 };
				let outline_base_color_mode = if options.outline_base_color_mode == ToonOutlineBaseColorMode::Replace { 1.0 } else { 0.0 };
				let outline_values = [outline_color[0], outline_color[1], outline_color[2], outline_color[3], outline_light_color[0], outline_light_color[1], outline_light_color[2], options.outline_width_scale.max(0.0), options.outline_offset_z, options.alpha, premultiplied_output, 0.0,
					read_outline_vertex_depth_scale(options), read_outline_base_color_blend(options), outline_base_color_mode, read_outline_base_color_scale(options),
					outline_uv_transform[0], outline_uv_transform[1], outline_uv_transform[2], outline_uv_transform[3],
					outline_tint_color[0], outline_tint_color[1], outline_tint_color[2], outline_tint_amount];
				for (value, source) in outline_blocks.values.iter_mut().zip(outline_values.iter()) {
					*value = *source as f32;
				}
				let block_index = read_uniform_block(gl, &mut outline_blocks);
				bind_block(gl, &mut outline_blocks, block_index);
			}
			if outline_feature_mask & TOON_OUTLINE_FEATURE_WIDTH_TEXTURE != 0 {
				self.bind_texture_unit(gl, OUTLINE_WIDTH_TEXTURE_UNIT, options.outline_width_texture);
			}
			if outline_feature_mask & TOON_OUTLINE_FEATURE_COLOR_TEXTURE != 0 {
				self.bind_texture_unit(gl, OUTLINE_COLOR_TEXTURE_UNIT, options.outline_color_texture);
			}
			let is_base_color_blended = outline_feature_mask & TOON_OUTLINE_FEATURE_BASE_COLOR != 0;
			if is_base_color_blended {
				self.bind_texture_unit(gl, BASE_COLOR_TEXTURE_UNIT, options.base_color_texture);
			}
			// 껍데기 꼭짓점 색이 없는 모형의 바탕색 섞기는 흰색으로 읽게. (그 어트리뷰트가 꺼진 버텍스 어레이에만 걸리는 기본값, 그린 뒤 처음 값 검정으로 돌린다)
			let is_outline_color_defaulted = is_base_color_blended && mesh.outline_color_buffer.get().is_none() && mesh.outline_color_source.borrow().is_none();
			if is_outline_color_defaulted {
				gl.set_device_constant_attribute(OUTLINE_VERTEX_COLOR_LOCATION, [1.0; 4]);
			}
			if let Some(on_before_draw) = options.on_before_draw {
				on_before_draw(outline_program, gl, ToonProgramKind::Outline);
				self.forget_uniform_values(outline_program);
			}
			self.apply_cull_face(gl, glow::FRONT);
			if is_base_color_blended {
				Renderer3D::apply_outline_color(gl, mesh, outline_vertex_array);
			}
			ToonRenderer::apply_vertex_array(gl, outline_vertex_array);
			let applied_render_state = self.apply_options_render_state(gl, options);
			draw_elements(gl, outline_index_start, outline_index_count, glow::UNSIGNED_INT);
			Renderer3D::release_draw_render_state(gl, applied_render_state);
			if is_outline_color_defaulted {
				gl.set_device_constant_attribute(OUTLINE_VERTEX_COLOR_LOCATION, [0.0, 0.0, 0.0, 1.0]);
			}
		}
		if parts & DRAW_PART_BODY == 0 || !options.is_body_drawn {
			unsafe {
				if is_transparent {
					crate::core::glstatecache::disable(gl, glow::BLEND);
				}
			}
			self.apply_cull_face(gl, glow::BACK);
			self.apply_front_face(gl, glow::CCW);
			self.renderer.frame_statistics.draw_call_count += draw_call_count;
			return;
		}

		// 몸. (모서리 어둠을 걸었으면 모서리 어둠 몸 프로그램, 짓지 못했으면 기본 칸)
		// 물체별 빛 목록은 프로그램을 고르기 전에 셈한다. (점광 자리 칸을 고치니 프로그램 칸을 빌리기 전에)
		let is_point_light_listed = light_feature_mask & POINT_LIGHT_LIST_KEYWORD_BIT != 0;
		let point_light_culled_mask = if is_point_light_listed {
			0
		}
		else {
			let batch_data = self.batch_data.borrow();
			let instance_data: &[f32] = if draw_bounds == DrawBounds::BatchData { &batch_data } else { &self.instance_data };
			self.renderer.read_point_light_culled_mask(options.light_set.unwrap_or(&self.light_set).get_light_environment(), draw_bounds, mesh, model_matrix, instance_count, instance_buffer, options.material.map(|material| material.get_material_base()), options.is_culled, instance_data, TOON_INSTANCE_FLOAT_COUNT, self.instance_buffer_shift)
		};
		if point_light_culled_mask != 0 {
			self.renderer.frame_statistics.culled_point_light_count += point_light_culled_mask.count_ones();
		}
		// 변형 표에서 변형 열쇠의 프로그램을 찾고, 그 열쇠가 없으면 점광 세 갈래를 넓힌 변형을, 그것도 없거나 지어지지 않았으면 바탕 프로그램을 돌려준다. (ensure_solid_variant 가 넓힌 변형을 고르고 돌아간 그리기)
		fn read_variant<'a>(variant_table: &'a HandleTable<(u32, u32, bool, u32, u32), Option<ToonProgramEntry>>, variant_key: (u32, u32, bool, u32, u32), base_entry: Option<&'a ToonProgramEntry>) -> Option<&'a ToonProgramEntry> {
			match variant_table.get(&variant_key) {
				Some(Some(entry)) => {
					Some(entry)
				}
				_ if variant_key.4 & POINT_LIGHT_LIST_KEYWORD_BIT != 0 => {
					// 점광 번호 목록을 도는 몸을 짓는 중이거나 짓지 못했으면 보통 변형이나 바탕 프로그램으로. (고른 점광을 유니폼에 모아 올린다)
					read_variant(variant_table, (variant_key.0, variant_key.1, variant_key.2, variant_key.3, variant_key.4 & !POINT_LIGHT_LIST_KEYWORD_BIT), base_entry)
				}
				Some(None) => {
					base_entry
				}
				None => {
					let wide_key = (variant_key.0, variant_key.1, variant_key.2, variant_key.3, read_wide_point_feature_mask(variant_key.4));
					match variant_table.get(&wide_key) {
						Some(Some(entry)) if wide_key != variant_key => {
							Some(entry)
						}
						_ => {
							base_entry
						}
					}
				}
			}
		}
		let solid_entry = match (self.ambient_occlusion_input.is_some(), self.ambient_occlusion_program_table.get(&key)) {
			(true, Some(Some(ambient_occlusion_set))) if is_ambient_occlusion_drawn => {
				read_variant(&self.solid_variant_table, (key.0, key.1, true, feature_mask, light_feature_mask), ambient_occlusion_set.solid.as_ref())
			}
			(true, Some(Some(_))) => {
				// 모서리 어둠 샘플러를 더하면 한도를 넘어 모서리 어둠 없이 그린다. (read_body_ambient_occlusion)
				read_variant(&self.solid_variant_table, (key.0, key.1, false, feature_mask, light_feature_mask), program_set.solid.as_ref())
			}
			(true, _) => {
				program_set.solid.as_ref()
			}
			_ => {
				read_variant(&self.solid_variant_table, (key.0, key.1, false, feature_mask, light_feature_mask), program_set.solid.as_ref())
			}
		};
		// 모든 갈래를 켠 몸이 없고 변형도 짓지 못했으면 몸을 건너뛴다. (원본 readSolidVariant 가 null)
		let Some(solid_entry) = solid_entry else {
			unsafe {
				if is_transparent {
					crate::core::glstatecache::disable(gl, glow::BLEND);
				}
			}
			self.apply_cull_face(gl, glow::BACK);
			self.apply_front_face(gl, glow::CCW);
			self.renderer.frame_statistics.draw_call_count += draw_call_count;
			return;
		};
		let solid_program = &solid_entry.program;
		solid_program.use_program(gl);
		self.upload_frame_block(gl);
		let light_set = options.light_set.unwrap_or(&self.light_set);
		// 품질 덜기가 지웠는데 이 몸이 아직 가진 갈래. (덜어 낸 변형을 짓는 동안 대신 그리는 기본 몸과 넓힌 변형, 그 갈래는 끈 값으로 올려 덜어 낸 변형과 같은 화면, 꼭 맞는 변형이면 0)
		let removed_draw_mask = self.quality_draw_feature_mask & solid_entry.feature_mask;
		let removed_light_mask = self.quality_light_feature_mask & solid_entry.light_feature_mask;
		#[cfg(test)]
		MASKED_FALLBACK_DRAWS.with(|count| count.set(count.get() + u32::from(removed_draw_mask | removed_light_mask != 0)));
		// 직접까지 구운 빛은 이 몸 프로그램이 구운 것을 받을 때만 뺀다. (짓는 동안 대신 그리는 기본 몸은 구운 것을 받지 않는다)
		let light_environment = light_set.get_light_environment();
		let is_baked_received = solid_entry.light_feature_mask & TOON_LIGHT_FEATURE_LIGHTMAP_DIFFUSE != 0 || (solid_entry.light_feature_mask & TOON_LIGHT_FEATURE_LIGHT_PROBE_DIFFUSE != 0 && light_environment.get_light_probes().is_some_and(|light_probes| light_probes.has_baked_lights()));
		let baked_light_mask = if is_baked_received { light_environment.read_baked_light_mask() } else { 0 };
		self.upload_light_uniforms(gl, solid_entry, light_set, removed_light_mask, baked_light_mask);
		if let Some(lightmap) = light_environment.read_lightmap(options.lightmap_index).filter(|_| solid_entry.light_feature_mask & TOON_LIGHT_FEATURE_LIGHTMAP_DIFFUSE != 0) {
			self.upload_lightmap(gl, solid_program, lightmap, options.lightmap_scale_offset, 1.0, solid_entry.light_feature_mask & TOON_LIGHT_FEATURE_LIGHTMAP_DIRECTION != 0);
		}
		if solid_entry.light_feature_mask & TOON_LIGHT_FEATURE_LIGHT_PROBE_DIFFUSE != 0 {
			let batch_data = self.batch_data.borrow();
			let instance_data: &[f32] = if draw_bounds == DrawBounds::BatchData { &batch_data } else { &self.instance_data };
			let sphere = self.renderer.read_draw_sphere(draw_bounds, mesh, model_matrix, instance_count, instance_buffer, instance_data, TOON_INSTANCE_FLOAT_COUNT, self.instance_buffer_shift, options.probe_anchor);
			ToonRenderer::upload_light_probes(gl, &solid_entry.program, light_set, &sphere);
		}
		if solid_entry.light_feature_mask & TOON_LIGHT_FEATURE_ENVIRONMENT_DIFFUSE != 0 {
			self.environment_block_buffer.bind(gl, light_set.get_light_environment(), false, 1.0);
		}
		if solid_entry.light_feature_mask & TOON_LIGHT_FEATURE_AMBIENT_OCCLUSION_COLOR != 0 {
			self.upload_ambient_occlusion_color(gl, solid_program);
		}
		let mut culled_point_light_count = 0;
		let mut body_vertex_array = body_vertex_array;
		if is_point_light_listed {
			let point_light_draw = PointLightDraw { draw_bounds, mesh, model_matrix, instance_count, instance_buffer, material: options.material.map(|material| material.get_material_base()), is_culled: options.is_culled };
			let listed_vertex_array;
			(culled_point_light_count, listed_vertex_array) = self.apply_draw_point_lights(gl, solid_program, &solid_entry.point_light_state, light_environment, &point_light_draw, baked_light_mask, read_removed_point_parts(removed_light_mask));
			body_vertex_array = listed_vertex_array.unwrap_or(body_vertex_array);
		}
		else {
			self.write_uniform_1i(gl, solid_program, "pointLightCulledMask", (point_light_culled_mask | (baked_light_mask & BAKED_POINT_LIGHT_MASK)) as i32);
		}
		let ramp_texture = light_set.get_light_response().get_ramp_texture();
		self.upload_draw_uniforms(gl, solid_program, model_matrix, is_skinned, instanced_mode, options.joint_matrices, instance_origin, mesh.is_skinned_drawable, instance_buffer);
		if let Some(morph_weights) = morph_weights {
			self.upload_morph_uniforms(gl, solid_program, mesh.morph.as_ref(), morph_weights);
		}
		if is_lod_faded {
			self.write_uniform_floats(gl, solid_program, "lodFade", 1, [lod_fade, 0.0, 0.0, 0.0]);
		}
		// 꼭짓점 그늘과 해 방향 덮기는 그 갈래를 켠 몸만 기본 블록 유니폼으로 그리기마다 올린다. (재질 블록에 빈 칸이 없어서다, 같은 값이면 건너뛴다)
		if feature_mask & TOON_DRAW_FEATURE_VERTEX_SHADE != 0 {
			self.write_uniform_floats(gl, solid_program, "vertexShadeSettings", 4, read_vertex_shade_settings(options));
		}
		let sun_direction_override = if feature_mask & TOON_DRAW_FEATURE_SUN_OVERRIDE != 0 { read_sun_direction_override(options) } else { None };
		if let Some(direction) = sun_direction_override {
			let sun_direction = read_sun_override_direction(direction, options.sun_direction_space, options.sun_direction_blend, model_matrix.get_elements(), &self.renderer.view_rotation, light_set.get_sun_direction());
			self.write_uniform_floats(gl, solid_program, "sunDirectionOverride", 3, [sun_direction[0], sun_direction[1], sun_direction[2], 0.0]);
		}
		// 램프 줄과 반사 램프 좌표 옮김 세기도 그 빛 갈래를 켠 몸만 그리기마다 올린다.
		if solid_entry.light_feature_mask & TOON_LIGHT_FEATURE_RAMP_ROWS != 0 {
			self.write_uniform_floats(gl, solid_program, "rampRow", 1, [options.ramp_row as f64, 0.0, 0.0, 0.0]);
		}
		if solid_entry.light_feature_mask & TOON_LIGHT_FEATURE_SPECULAR_RAMP != 0 {
			self.write_uniform_floats(gl, solid_program, "specularRampOffsetStrength", 1, [read_specular_ramp_offset_strength(options), 0.0, 0.0, 0.0]);
		}
		// 매트캡 꼴과 매트캡 전용 노멀 맵도 그 갈래를 켠 몸만 올린다. (돌림은 cos, sin 으로, UV 배는 1 / 배로)
		if feature_mask & TOON_DRAW_FEATURE_MATCAP_TRANSFORM != 0 {
			let matcap_uv_rotation = read_matcap_uv_rotation(options);
			self.write_uniform_floats(gl, solid_program, "matcapShape", 4, [read_matcap_blur(options), 1.0 / read_matcap_uv_scale(options), matcap_uv_rotation.cos(), matcap_uv_rotation.sin()]);
			self.write_uniform_floats(gl, solid_program, "matcapOptions", 2, [if options.is_matcap_roll_stabilized { 1.0 } else { 0.0 }, if options.is_matcap_mask_inverted { 1.0 } else { 0.0 }, 0.0, 0.0]);
		}
		if feature_mask & TOON_DRAW_FEATURE_MATCAP_NORMAL_TEXTURE != 0 {
			self.write_uniform_floats(gl, solid_program, "matcapNormalScale", 1, [read_matcap_normal_scale(options), 0.0, 0.0, 0.0]);
			self.write_uniform_floats(gl, solid_program, "matcapNormalUvTransform", 4, options.matcap_normal_uv_transform);
			self.write_uniform_floats(gl, solid_program, "isMatcapNormalTwoChannel", 1, [if is_two_channel_texture(read_matcap_normal_texture(options)) { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0]);
		}
		// 해칭, 시차, 빛남 애니메이션도 그 갈래를 켠 몸만 올린다. (시간 색은 속도가 0 이면 흰색으로 올려 곱이 1 이 된다)
		if feature_mask & TOON_DRAW_FEATURE_HATCHING != 0 {
			self.write_uniform_floats(gl, solid_program, "hatchingLevels", 4, read_hatching_levels(options));
			self.write_uniform_floats(gl, solid_program, "hatchingSettings", 2, [read_hatching_scale(options), read_hatching_strength(options), 0.0, 0.0]);
		}
		if feature_mask & TOON_DRAW_FEATURE_PARALLAX != 0 {
			self.write_uniform_floats(gl, solid_program, "parallaxSettings", 3, [read_parallax_scale(options), read_parallax_offset(options), if is_parallax_height_from_control(options) { 1.0 } else { 0.0 }, 0.0]);
		}
		if feature_mask & TOON_DRAW_FEATURE_EMISSION_ANIMATION != 0 {
			let emission_scroll = read_emission_scroll(options);
			let emission_color_shift_speed = read_emission_color_shift_speed(options);
			let emission_color_shift = if emission_color_shift_speed != 0.0 { read_emission_color_shift(options) } else { [1.0; 3] };
			let emission_view_shift = read_emission_view_shift(options);
			self.write_uniform_floats(gl, solid_program, "emissionAnimation", 4, [emission_scroll[0], emission_scroll[1], read_emission_rotation_speed(options), if options.is_emission_ping_pong { 1.0 } else { 0.0 }]);
			self.write_uniform_floats(gl, solid_program, "emissionColorShift", 4, [emission_color_shift[0], emission_color_shift[1], emission_color_shift[2], emission_color_shift_speed]);
			self.write_uniform_floats(gl, solid_program, "emissionViewShift", 4, [emission_view_shift[0], emission_view_shift[1], emission_view_shift[2], read_emission_view_shift_amount(options)]);
		}
		if is_dissolved {
			self.upload_dissolve_uniforms(gl, solid_program, options);
		}
		if feature_mask & TOON_DRAW_FEATURE_UV_MOTION != 0 {
			self.upload_uv_motion_uniforms(gl, solid_program, options);
		}
		if feature_mask & (TOON_DRAW_FEATURE_CHARACTER_SHADOW | TOON_DRAW_FEATURE_SHADOW_EXTINCTION) != 0 {
			self.upload_shadow_region_uniforms(gl, solid_program, options.receives_character_shadow, read_shadow_extinction(options));
		}
		// 재질 값은 블록 하나로. (값이 같은 블록은 하나, 그리기마다 bind_buffer_base 하나)
		{
			let block_index = self.find_known_material_block(known_material_block.filter(|_| removed_draw_mask == 0)).unwrap_or_else(|| self.renderer.read_material_block_index(gl, |values| write_masked_material_block_values(values, options, removed_draw_mask)));
			self.renderer.bind_material_block(gl, block_index);
		}
		// 늘 묶는 텍스처. (이미 묶인 유닛은 한 번에 걸러 낸다, 묶는 차례는 목록의 차례다)
		let mut binding_list = [(0u32, None); BODY_TEXTURE_UNIT_COUNT];
		let mut binding_count = 0;
		let mut push_binding = |unit: u32, texture: GlTexture| {
			binding_list[binding_count] = (unit, Some(texture));
			binding_count += 1;
		};
		let read_texture = |texture: Option<GlTexture>| self.read_bound_texture(texture);
		push_binding(SHADOW_TEXTURE_UNIT, self.read_active_shadow_input().map(|shadow_input| shadow_input.depth_texture).unwrap_or(self.empty_shadow_texture));
		push_binding(BASE_COLOR_TEXTURE_UNIT, read_texture(options.base_color_texture));
		push_binding(EMISSIVE_TEXTURE_UNIT, read_texture(options.emissive_texture));
		push_binding(DECAL_TEXTURE_UNIT, read_texture(options.decal_texture));
		push_binding(RAMP_TEXTURE_UNIT, read_texture(ramp_texture));
		push_binding(MATCAP_TEXTURE_UNIT, read_texture(options.matcap_texture));
		push_binding(ANGEL_RING_TEXTURE_UNIT, read_texture(options.angel_ring_texture));
		push_binding(NORMAL_TEXTURE_UNIT, read_texture(options.normal_texture));
		push_binding(MASK_TEXTURE_UNIT, read_texture(options.mask_texture));
		push_binding(SHADE_COLOR_TEXTURE_UNIT, read_texture(options.shade_color_texture));
		push_binding(FACE_SHADOW_TEXTURE_UNIT, read_texture(options.face_shadow_texture));
		// 컨트롤 텍스처는 머리카락 하이라이트 이동이나 램프 줄 고르기, 시차 높이를 쓰는 그리기만 묶는다. (원본 DRAW_STATE_CONTROL_TEXTURE)
		push_binding(CONTROL_TEXTURE_UNIT, read_texture(read_bound_control_texture(options)));
		if feature_mask & TOON_DRAW_FEATURE_MATCAP_NORMAL_TEXTURE != 0 {
			push_binding(MATCAP_NORMAL_TEXTURE_UNIT, read_texture(read_matcap_normal_texture(options)));
		}
		if feature_mask & TOON_DRAW_FEATURE_HATCHING != 0 {
			push_binding(HATCHING_TEXTURE_UNIT, read_texture(read_hatching_texture(options)));
		}
		push_binding(LOCAL_SHADOW_TEXTURE_UNIT, self.read_active_local_shadow_input().map(|local_shadow_input| local_shadow_input.depth_texture).unwrap_or(self.empty_shadow_texture));
		if let Some(ambient_occlusion_input) = self.ambient_occlusion_input.as_ref() {
			push_binding(AMBIENT_OCCLUSION_TEXTURE_UNIT, ambient_occlusion_input.texture);
		}
		ToonRenderer::bind_texture_list(gl, &binding_list[..binding_count]);
		for (texture_index, (uniform_name, texture)) in options.textures.iter().take(TOON_MAXIMUM_MATERIAL_TEXTURES).enumerate() {
			let unit = FIRST_MATERIAL_TEXTURE_UNIT + texture_index as u32;
			self.bind_texture_unit(gl, unit, Some(*texture));
			self.write_uniform_1i(gl, solid_program, uniform_name, unit as i32);
		}
		// 고른 유닛은 그리기마다 0 으로 되돌리지 않는다. (다음 그리기가 같은 유닛만 바꾸면 active_texture 없이 bind_texture 하나로, 프레임 끝에 restore_state 가 돌린다)
		if let Some(on_before_draw) = options.on_before_draw {
			// 확장 콜백에는 지금까지처럼 유닛 0 을 고른 채 넘긴다.
			Renderer3D::apply_active_texture(gl, glow::TEXTURE0);
			on_before_draw(solid_program, gl, ToonProgramKind::Solid);
			self.forget_uniform_values(solid_program);
		}
		if feature_mask & TOON_DRAW_FEATURE_SURFACE_COVERAGE != 0 {
			self.write_uniform_floats(gl, solid_program, "textureAlphaIgnored", 1, [if is_draw_alpha_ignored(options) { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0]);
		}
		self.apply_draw_cull_mode(gl, cull_mode, false);
		ToonRenderer::apply_vertex_array(gl, body_vertex_array);
		// PCSS 와 그림자 꿰뚫음 몸은 해 그림자 유닛을 비교를 끈 샘플러 객체로 읽고, 그린 뒤 바로 풀어 다른 프로그램의 비교 읽기를 지킨다.
		let is_shadow_depth_read = solid_entry.is_shadow_depth_read;
		if is_shadow_depth_read {
			self.bind_shadow_depth_sampler(gl, true);
		}
		let applied_render_state = self.apply_options_render_state(gl, options);
		draw_elements(gl, index_start, index_count, mesh.body_index_component_type);
		Renderer3D::release_draw_render_state(gl, applied_render_state);
		if is_shadow_depth_read {
			self.bind_shadow_depth_sampler(gl, false);
		}
		self.apply_draw_cull_mode(gl, cull_mode, true);
		unsafe {
			if is_transparent {
				crate::core::glstatecache::disable(gl, glow::BLEND);
			}
		}
		self.renderer.frame_statistics.culled_point_light_count += culled_point_light_count;
		self.apply_front_face(gl, glow::CCW);
		self.renderer.frame_statistics.draw_call_count += draw_call_count;
	}

	//==============================================================================
	/// 빛 설정. (해가 비추는 방향, 해의 색, 하늘색, 땅색, 모두 선형 색 0 ~, HDR 이면 1 을 넘어도 된다, 기본 빛 묶음)
	///
	/// # 인자
	/// - `sun_direction`: 해가 비추는 방향. ([x, y, z], 빛이 나아가는 쪽)
	/// - `sun_color`: 해의 선형 색.
	/// - `sky_color`: 위에서 오는 바탕빛의 선형 색.
	/// - `ground_color`: 아래에서 오는 바탕빛의 선형 색.
	//==============================================================================
	pub fn set_light(&mut self, sun_direction: [f64; 3], sun_color: [f64; 3], sky_color: [f64; 3], ground_color: [f64; 3]) {
		self.light_set.set_light(sun_direction, sun_color, sky_color, ground_color);
	}

	//==============================================================================
	/// 해가 비추는 방향 설정. (빛이 나아가는 쪽, toonlightset.rs 머리말)
	///
	/// # 인자
	/// - `sun_direction`: 빛이 나아가는 방향. ([x, y, z], SkinnedModelRenderer::set_sun_direction(x, y, z)은 반대로 면에서 해 쪽이라 부호를 뒤집는다)
	//==============================================================================
	pub fn set_sun_direction(&mut self, sun_direction: [f64; 3]) {
		self.light_set.set_sun_direction(sun_direction);
	}

	//==============================================================================
	/// 해가 비추는 방향 반환. (ShadowMap::update_light_matrix 에 `into()` 로 넘긴다)
	///
	/// # 돌려줌
	/// 해가 비추는 방향. ([x, y, z])
	//==============================================================================
	pub fn get_sun_direction(&self) -> [f64; 3] {
		self.light_set.get_sun_direction()
	}

	//==============================================================================
	/// 채움 빛 설정. (빛이 나아가는 방향과 선형 색)
	///
	/// # 인자
	/// - `fill_direction`: 빛이 나아가는 방향. ([x, y, z])
	/// - `fill_color`: 선형 색. (0 이면 없음)
	//==============================================================================
	pub fn set_fill_light(&mut self, fill_direction: [f64; 3], fill_color: [f64; 3]) {
		self.light_set.set_fill_light(fill_direction, fill_color);
	}

	//==============================================================================
	/// 림 빛 설정. (ToonLightSet::set_rim_light, 선형 색, 거듭제곱, 부드러움 0 ~ 1, 해를 받는 쪽에만 둘 몫 0 ~ 1)
	///
	/// # 인자
	/// - `rim_color`: 더할 선형 색.
	/// - `rim_power`: 거듭제곱. (0 이면 없음)
	/// - `rim_feather`: 0 단단한 테 ~ 1 부드러운 테.
	/// - `rim_light_mask`: 1 이면 해를 받는 쪽에만.
	//==============================================================================
	pub fn set_rim_light(&mut self, rim_color: [f64; 3], rim_power: f64, rim_feather: f64, rim_light_mask: f64) {
		self.light_set.set_rim_light(rim_color, rim_power, rim_feather, rim_light_mask);
	}

	//==============================================================================
	/// 림 들기 설정. (ToonLightSet::set_rim_lift, 림의 거듭제곱에 드는 1 - N.V 에 더할 값, 유한하지 않거나 0 이면 끔)
	/// - 0 이 아니고 림 빛이 있는 빛 묶음만 빛 기능 비트 rimLift 로 그린다.
	///
	/// # 인자
	/// - `rim_lift`: 더할 값. (0 보다 크면 림이 면 안쪽까지 들어온다)
	///
	/// # 예제
	/// 면 안쪽까지 들어오는 림
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn set_soft_rim(renderer: &mut ToonRenderer) {
	/// 	renderer.set_rim_light([0.6, 0.65, 0.8], 2.5, 1.0, 0.0);
	/// 	renderer.set_rim_lift(0.2);
	/// }
	/// ```
	//==============================================================================
	pub fn set_rim_lift(&mut self, rim_lift: f64) {
		self.light_set.set_rim_lift(rim_lift);
	}

	//==============================================================================
	/// 하이라이트 설정. (ToonLightSet::set_specular, 세기, 지수, 부드러움 0 ~ 1, 선형 색)
	///
	/// # 인자
	/// - `specular_strength`: 세기. (0 이면 없음)
	/// - `specular_exponent`: 블린 퐁 지수.
	/// - `specular_feather`: 0 단단한 점 ~ 1 부드러운 빛.
	/// - `specular_color`: 선형 색.
	//==============================================================================
	pub fn set_specular(&mut self, specular_strength: f64, specular_exponent: f64, specular_feather: f64, specular_color: [f64; 3]) {
		self.light_set.set_specular(specular_strength, specular_exponent, specular_feather, specular_color);
	}

	//==============================================================================
	/// 점광과 스포트라이트 설정. (ToonLightSet::set_point_lights)
	///
	/// # 인자
	/// - `point_light_list`: 점광과 스포트라이트 목록. (ToonLightSet::set_point_lights 의 꼴)
	//==============================================================================
	pub fn set_point_lights(&mut self, point_light_list: &[ToonPointLight]) {
		self.light_set.set_point_lights(point_light_list);
	}

	//==============================================================================
	/// 점광 수의 한도 설정. (ToonLightSet::set_point_light_limit)
	///
	/// # 인자
	/// - `point_light_limit`: 받을 점광 수. (0 ~ TOON_MAXIMUM_POINT_LIGHTS)
	//==============================================================================
	pub fn set_point_light_limit(&mut self, point_light_limit: usize) {
		self.light_set.set_point_light_limit(point_light_limit);
	}

	//==============================================================================
	/// 그늘 셋 설정. (ToonLightSet::set_shade, 유니티 툰 셰이더의 바탕, 1 차 그늘, 2 차 그늘)
	///
	/// # 인자
	/// - `shade`: 바탕에서 1 차, 2 차 그늘로 넘어가는 문턱, 부드러움, 색. (ToonShade)
	//==============================================================================
	pub fn set_shade(&mut self, shade: ToonShade) {
		self.light_set.set_shade(shade);
	}

	//==============================================================================
	/// 그늘 램프 설정. (ToonLightSet::set_shade_ramp)
	///
	/// # 인자
	/// - `positions`: 칸마다의 자리.
	/// - `colors`: 칸마다의 선형 배.
	/// - `feathers`: 칸마다의 부드러움.
	/// - `is_half_lambert`: 반 램버트로 셀지.
	//==============================================================================
	pub fn set_shade_ramp(&mut self, positions: &[f64], colors: &[[f64; 3]], feathers: &[f64], is_half_lambert: bool) {
		self.light_set.set_shade_ramp(positions, colors, feathers, is_half_lambert);
	}

	//==============================================================================
	/// 그늘 램프 끄기. (부드러운 램버트)
	//==============================================================================
	pub fn clear_shade_ramp(&mut self) {
		self.light_set.clear_shade_ramp();
	}

	//==============================================================================
	/// 고른 칸 설정. (ToonLightSet::set_band_count, 0 이면 부드럽게)
	///
	/// # 인자
	/// - `band_count`: 칸 수.
	//==============================================================================
	pub fn set_band_count(&mut self, band_count: u32) {
		self.light_set.set_band_count(band_count);
	}

	//==============================================================================
	/// 회색 칸 램프 설정. (ToonLightSet::set_band_ramp)
	///
	/// # 인자
	/// - `thresholds`: 오름차순 문턱.
	/// - `values`: 칸마다의 받는 몫.
	/// - `is_half_lambert`: 반 램버트로 셀지.
	//==============================================================================
	pub fn set_band_ramp(&mut self, thresholds: &[f64], values: &[f64], is_half_lambert: bool) {
		self.light_set.set_band_ramp(thresholds, values, is_half_lambert);
	}

	//==============================================================================
	/// 램프 텍스처 설정. (ToonLightSet::set_ramp_texture, None 이면 칸으로)
	///
	/// # 인자
	/// - `ramp_texture`: create_texture 로 지은 램프 텍스처나 None.
	/// - `is_half_lambert`: 반 램버트로 셀지.
	//==============================================================================
	pub fn set_ramp_texture(&mut self, ramp_texture: Option<GlTexture>, is_half_lambert: bool) {
		self.light_set.set_ramp_texture(ramp_texture, is_half_lambert);
	}

	//==============================================================================
	/// 여러 줄 램프 텍스처 설정. (ToonLightSet::set_ramp_texture_with_options, 원본 setRampTexture 의 셋째 인자 options)
	/// - 줄 r 은 v = (r + 0.5) / 전체 줄 수에서 읽는다. 위에서 row_count 줄이 확산 줄이고, has_specular_rows 면 그 아래 row_count 줄이 반사 줄이다.
	/// - 그리기마다 ToonDrawOptions 의 ramp_row 나 ramp_row_from_control 로 줄을 고른다. (붕괴3rd 의 Multi-Channel 2D Ramp)
	///
	/// # 인자
	/// - `ramp_texture`: create_texture 로 지은 램프 텍스처나 None.
	/// - `is_half_lambert`: 반 램버트로 셀지.
	/// - `options`: 줄 수와 반사 줄. (ToonRampTextureOptions::default() 면 set_ramp_texture 와 같다)
	///
	/// # 예제
	/// 확산 줄 셋과 반사 줄 셋을 가진 램프 텍스처
	/// ```rust,no_run
	/// use vanilla::{ToonRampTextureOptions, ToonRenderer};
	///
	/// fn setup(renderer: &mut ToonRenderer, ramp_texture: vanilla::core::graphic::GlTexture) {
	/// 	renderer.set_ramp_texture_with_options(Some(ramp_texture), true, ToonRampTextureOptions { row_count: 3, has_specular_rows: true });
	/// }
	/// ```
	//==============================================================================
	pub fn set_ramp_texture_with_options(&mut self, ramp_texture: Option<GlTexture>, is_half_lambert: bool, options: ToonRampTextureOptions) {
		self.light_set.set_ramp_texture_with_options(ramp_texture, is_half_lambert, options);
	}

	//==============================================================================
	/// 반사 램프 설정. (ToonLightSet::set_specular_ramp, 원본 setSpecularRamp, 하이라이트의 블린 퐁 값을 램프 좌표로 읽은 색)
	/// - 칸은 4 개까지, 그늘 램프 칸과 같은 셈이다. 램프 텍스처에 반사 줄이 있으면 그것이 먼저다.
	///
	/// # 인자
	/// - `specular_ramp`: 칸 자리, 색, 부드러움. (칸이 둘보다 적으면 비운 것과 같다)
	///
	/// # 예제
	/// 어두운 파랑에서 밝은 하늘색으로 가는 반사 램프
	/// ```rust,no_run
	/// use vanilla::{ToonRenderer, ToonSpecularRamp};
	///
	/// fn setup(renderer: &mut ToonRenderer) {
	/// 	renderer.set_specular(1.0, 16.0, 0.0, [1.0, 1.0, 1.0]);
	/// 	renderer.set_specular_ramp(ToonSpecularRamp { positions: vec![0.0, 0.3, 0.8], colors: vec![[0.0, 0.0, 0.0], [0.05, 0.2, 0.6], [0.25, 0.5, 1.0]], feathers: vec![0.0, 0.0, 0.0] });
	/// }
	/// ```
	//==============================================================================
	pub fn set_specular_ramp(&mut self, specular_ramp: ToonSpecularRamp) {
		self.light_set.set_specular_ramp(specular_ramp);
	}

	//==============================================================================
	/// 반사 램프 비우기. (ToonLightSet::clear_specular_ramp, 원본 clearSpecularRamp, 0.5 문턱의 하이라이트로)
	//==============================================================================
	pub fn clear_specular_ramp(&mut self) {
		self.light_set.clear_specular_ramp();
	}

	//==============================================================================
	/// 림 그늘 설정. (ToonLightSet::set_rim_shade, 원본 setRimShade, 가장자리의 확산에 색을 곱한다, 세기가 0 이하면 없음)
	///
	/// # 인자
	/// - `color`: 곱할 선형 색. [r, g, b]
	/// - `strength`: 세기. (0 ~ 1, 0 이면 없음)
	/// - `border`: 그늘이 갈리는 프레넬 값. (원본 기본 0.5)
	/// - `feather`: 경계의 반 너비. (원본 기본 0.1)
	/// - `fresnel_power`: 프레넬 거듭제곱. (원본 기본 1)
	/// - `normal_strength`: 노멀 맵을 따르는 몫. (원본 기본 1)
	///
	/// # 예제
	/// 림 그늘과 역광을 함께 건 해가 뒤에 있는 장면
	/// ```rust,no_run
	/// use vanilla::{ToonBacklight, ToonRenderer};
	///
	/// fn set_edge_lights(renderer: &mut ToonRenderer) {
	///     renderer.set_light([0.2, -0.3, 1.0], [1.0, 0.95, 0.9], [0.35, 0.4, 0.5], [0.15, 0.12, 0.1]);
	///     renderer.set_rim_shade([0.3, 0.3, 0.45], 0.7, 0.5, 0.1, 1.5, 1.0);
	///     renderer.set_backlight(ToonBacklight { color: [1.0, 0.75, 0.5], border: 0.4, feather: 0.06, ..ToonBacklight::default() });
	/// }
	/// ```
	//==============================================================================
	pub fn set_rim_shade(&mut self, color: [f64; 3], strength: f64, border: f64, feather: f64, fresnel_power: f64, normal_strength: f64) {
		self.light_set.set_rim_shade(color, strength, border, feather, fresnel_power, normal_strength);
	}

	//==============================================================================
	/// 역광 설정. (ToonLightSet::set_backlight, 원본 setBacklight, 해가 뒤에 있을 때 가장자리에 드는 빛, 색이 모두 0 이하면 없음)
	///
	/// # 인자
	/// - `backlight`: 역광. (ToonBacklight::default() 는 없음)
	//==============================================================================
	pub fn set_backlight(&mut self, backlight: ToonBacklight) {
		self.light_set.set_backlight(backlight);
	}

	//==============================================================================
	/// 빛 꼴 설정.
	///
	/// # 인자
	/// - `light_model`: 빛 꼴. (is_energy_normalized 가 true 면 바탕색 x 빛을 π 로 나눈다)
	//==============================================================================
	pub fn set_light_model(&mut self, light_model: ToonLightModel) {
		self.light_set.set_light_model(light_model);
	}

	//==============================================================================
	/// 바깥선 색 설정. (sRGB 0 ~ 1 과 알파)
	///
	/// # 인자
	/// - `outline_color`: [r, g, b, a] (sRGB 0 ~ 1 과 알파)
	//==============================================================================
	pub fn set_outline_color(&mut self, outline_color: [f64; 4]) {
		self.outline_color = outline_color;
		self.renderer.mark_frame_changed();
	}

	//==============================================================================
	/// 껍데기 바깥선의 거리 배 설정. (기준 거리에서 지은 굵기, 멀면 그만큼 굵게 밀어 화면 굵기를 맞춘다, 배는 가장 작은 것과 큰 것 사이, 기준 거리 0 이면 끔)
	/// - 원근 카메라에서만 건다. 꼭짓점마다 카메라까지의 거리 / 기준 거리 를 굵기에 곱한다. (길티기어 Xrd 처럼 거리와 상관없이 비슷한 화면 굵기)
	///
	/// # 인자
	/// - `reference_distance`: 지은 굵기 그대로인 거리. (0 이면 끔)
	/// - `minimum_scale`: 가장 작은 배.
	/// - `maximum_scale`: 가장 큰 배.
	//==============================================================================
	pub fn set_outline_distance_scale(&mut self, reference_distance: f64, minimum_scale: f64, maximum_scale: f64) {
		let minimum_scale = minimum_scale.max(0.0);
		self.outline_distance_scale = [reference_distance.max(0.0), minimum_scale, maximum_scale.max(minimum_scale)];
		self.renderer.mark_frame_changed();
	}

	//==============================================================================
	/// 껍데기 바깥선이 멀면 사라지는 거리 설정. (가까운 거리 이하는 지은 굵기, 먼 거리 이상은 0, 사이는 smoothstep, 먼 거리가 가까운 거리 이하면 끔, 유니티 툰 셰이더의 Nearest, Farthest Distance)
	///
	/// # 인자
	/// - `near_distance`: 지은 굵기 그대로인 거리.
	/// - `far_distance`: 굵기가 0 이 되는 거리.
	//==============================================================================
	pub fn set_outline_fade_distance(&mut self, near_distance: f64, far_distance: f64) {
		self.outline_fade_distance = [near_distance.max(0.0), far_distance.max(0.0)];
		self.renderer.mark_frame_changed();
	}

	//==============================================================================
	/// 껍데기 바깥선이 사라지는 거리 반환. ([가까운 거리, 먼 거리])
	///
	/// # 돌려줌
	/// [가까운 거리, 먼 거리]
	//==============================================================================
	pub fn get_outline_fade_distance(&self) -> [f64; 2] {
		self.outline_fade_distance
	}

	//==============================================================================
	/// 받을 점광과 스포트라이트 그림자 설정. (ShadowAtlas 나 None, 세기 0 ~ 1, 아틀라스는 기본 빛 묶음의 점광 목록으로 지은 것)
	/// - 기본 빛 묶음의 장면 빛에 건다. (LightEnvironment::set_shadow_atlas 와 같다, 장면 빛에 바로 걸어도 다음 begin_frame 이 읽는다)
	/// - 한 번만 걸면 된다. ShadowAtlas::update_lights 로 빛을 옮기거나 칸 나눔과 해상도를 바꾸면 begin_frame 이 따라간다. (빛의 자리는 깊이를 마지막으로 그린 때의 것)
	///
	/// # 인자
	/// - `shadow_atlas`: ShadowAtlas 나 None.
	/// - `strength`: 그림자 세기. (0 ~ 1)
	//==============================================================================
	pub fn set_local_shadows(&mut self, shadow_atlas: Option<&ShadowAtlas>, strength: f64) {
		let light_environment = self.light_set.get_light_environment_mut();
		light_environment.set_shadow_atlas(shadow_atlas, strength);
		self.received_shadow_version = light_environment.get_shadow_version();
		self.apply_local_shadow_input();
	}

	//==============================================================================
	/// 받을 점광 그림자 입력 짓기. (원본 applyLocalShadowInput, 기본 빛 묶음의 장면 빛이 쥔 아틀라스에서, set_local_shadows 와 장면 빛의 아틀라스가 바뀐 begin_frame)
	//==============================================================================
	fn apply_local_shadow_input(&mut self) {
		self.renderer.mark_frame_changed();
		let light_environment = self.light_set.get_light_environment();
		let strength = light_environment.get_shadow_atlas_strength();
		self.local_shadow_input = light_environment.get_received_shadow_atlas().map(|shadow_atlas| {
			let mut local_shadow_input = ToonLocalShadowInput { shadow_atlas: shadow_atlas.clone(), received_version: 0, depth_texture: shadow_atlas.target.get().depth_texture, light_list: Vec::new(), grid_size: 1.0, tile_size: 1.0, texel_size: 1.0, strength: strength.clamp(0.0, 1.0) };
			local_shadow_input.write_values();
			local_shadow_input
		});
	}

	//==============================================================================
	/// 빛 색 쓰기 설정. (ToonLightSet::set_light_color_usage)
	///
	/// # 인자
	/// - `light_color_usage`: 칸마다 해의 색을 쓸지. (ToonLightColorUsage, 0 ~ 1 사이 몫은 set_light_color_usage_amount)
	//==============================================================================
	pub fn set_light_color_usage(&mut self, light_color_usage: ToonLightColorUsage) {
		self.light_set.set_light_color_usage(light_color_usage);
	}

	//==============================================================================
	/// 빛 색 쓰기를 0 ~ 1 몫으로 설정. (원본 setLightColorUsageAmount, ToonLightSet::set_light_color_usage_amount)
	///
	/// # 인자
	/// - `light_color_usage_amount`: 칸마다 해의 색을 쓰는 몫. (ToonLightColorUsageAmount, 1 은 true, 0 은 false 와 같다)
	//==============================================================================
	pub fn set_light_color_usage_amount(&mut self, light_color_usage_amount: ToonLightColorUsageAmount) {
		self.light_set.set_light_color_usage_amount(light_color_usage_amount);
	}

	//==============================================================================
	/// 빛 세기 막기 설정. (ToonLightSet::set_light_intensity_limited, 기본 true)
	///
	/// # 인자
	/// - `is_limited`: true 면 빛마다 받은 몫을 1 로 막는다. (기본 true)
	//==============================================================================
	pub fn set_light_intensity_limited(&mut self, is_limited: bool) {
		self.light_set.set_light_intensity_limited(is_limited);
	}

	//==============================================================================
	/// 그늘 쪽 림 빛 설정. (ToonLightSet::set_shade_rim_light)
	///
	/// # 인자
	/// - `shade_rim_color`: 더할 선형 색.
	/// - `shade_rim_power`: 거듭제곱. (0 이면 없음)
	//==============================================================================
	pub fn set_shade_rim_light(&mut self, shade_rim_color: [f64; 3], shade_rim_power: f64) {
		self.light_set.set_shade_rim_light(shade_rim_color, shade_rim_power);
	}

	//==============================================================================
	/// 껍데기 바깥선의 거리 배 반환. ([기준 거리, 가장 작은 배, 가장 큰 배])
	///
	/// # 돌려줌
	/// [기준 거리, 가장 작은 배, 가장 큰 배]
	//==============================================================================
	pub fn get_outline_distance_scale(&self) -> [f64; 3] {
		self.outline_distance_scale
	}

	//==============================================================================
	/// HDR 출력 설정. (true 면 감마를 걸지 않은 선형 색을 낸다, ToonPostProcess 의 실수 렌더 타겟에 그릴 때)
	///
	/// # 인자
	/// - `is_hdr_output`: true 면 감마를 걸지 않은 선형 색을 낸다.
	//==============================================================================
	pub fn set_hdr_output(&mut self, is_hdr_output: bool) {
		self.is_hdr_output = is_hdr_output;
		self.renderer.mark_frame_changed();
	}

	//==============================================================================
	/// HDR 출력인지 반환. (set_hdr_output 의 값, 원본 isHdrOutput)
	///
	/// # 돌려줌
	/// 감마를 걸지 않은 선형 색을 내면 true.
	///
	/// # 예제
	/// 후처리 뒤 자리에서 잠깐 화면 색으로 그리고 되돌리기
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn draw_screen_color(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_hdr_output(true);
	/// 	let is_hdr_output = renderer.is_hdr_output();
	/// 	renderer.set_hdr_output(false);
	/// 	renderer.set_hdr_output(is_hdr_output);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn is_hdr_output(&self) -> bool {
		self.is_hdr_output
	}

	//==============================================================================
	/// 받을 그림자 설정. (ShadowMap 이나 None, 세기 0 ~ 1, 원본 기본 세기는 0.6)
	/// - 기본 빛 묶음의 장면 빛에 건다. (LightEnvironment::set_shadow_map 과 같다, 장면 빛에 바로 걸어도 다음 begin_frame 이 읽는다)
	/// - 한 번만 걸면 된다. ShadowMap 의 빛 행렬(update_light_matrix, update_character_light_matrix, fit_character_light_matrix), 치우침, 빛 각반지름, 해상도, 캐릭터 칸을 바꾸면 begin_frame 이 따라간다.
	///   빛 행렬은 깊이를 마지막으로 그린 때의 것으로 읽는다. 빛을 옮기고 깊이를 다시 그리지 않은 프레임에도 그림자가 어긋나지 않는다.
	///
	/// # 인자
	/// - `shadow_map`: 받을 ShadowMap. (None 이면 그림자를 받지 않는다)
	/// - `strength`: 그림자 세기 0 ~ 1.
	///
	/// # 예제
	/// 한 번만 걸고 프레임마다 해를 돌리기
	/// ```rust,no_run
	/// use vanilla::{Camera3D, DrawQueue3D, GlContext, Matrix4, ShadowMap, ToonDrawOptions, ToonMesh, ToonRenderer, Vector3};
	///
	/// fn draw_turning_sun(gl: &GlContext, renderer: &mut ToonRenderer, camera: &Camera3D, mesh: &ToonMesh) -> Result<(), String> {
	/// 	let mut shadow_map = ShadowMap::new(gl, 1024)?;
	/// 	renderer.set_shadow(Some(&shadow_map), 0.8);
	/// 	let mut queue = DrawQueue3D::new();
	/// 	for frame_index in 0..3 {
	/// 		let angle = frame_index as f64 * 0.3;
	/// 		shadow_map.update_light_matrix(Vector3::zero(), Vector3::create(angle.sin(), -1.0, -angle.cos()), 5.0, 0.5, 30.0);
	/// 		queue.clear();
	/// 		queue.add_mesh(mesh, &Matrix4::create_identity(), ToonDrawOptions::default());
	/// 		queue.draw_shadows(gl, renderer, &shadow_map);
	/// 		queue.draw(gl, renderer, camera);
	/// 	}
	/// 	shadow_map.destroy(gl);
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow(&mut self, shadow_map: Option<&ShadowMap>, strength: f64) {
		let light_environment = self.light_set.get_light_environment_mut();
		light_environment.set_shadow_map(shadow_map, strength);
		self.received_shadow_version = light_environment.get_shadow_version();
		self.apply_shadow_input();
	}

	//==============================================================================
	/// 받을 해 그림자 입력 짓기. (원본 applyShadowInput, 기본 빛 묶음의 장면 빛이 쥔 판에서, set_shadow 와 장면 빛의 판이 바뀐 begin_frame)
	//==============================================================================
	fn apply_shadow_input(&mut self) {
		self.renderer.mark_frame_changed();
		let shadow_filter = self.shadow_filter;
		let light_environment = self.light_set.get_light_environment();
		let strength = light_environment.get_shadow_strength();
		self.shadow_input = light_environment.get_received_shadow_map().map(|shadow_map| ToonShadowInput::new(shadow_map, strength, shadow_filter));
	}

	//==============================================================================
	/// 받은 해 그림자의 치우침과 거르기 값을 지금 거르기로 다시 셈하기. (거르기를 바꿀 때)
	//==============================================================================
	fn refresh_shadow_input_values(&mut self) {
		let shadow_filter = self.shadow_filter;
		// 깊이 텍스처로 받은 것은 캐릭터 칸이 없다.
		for shadow_input in self.shadow_input.iter_mut().chain(self.texture_shadow_input.iter_mut()) {
			shadow_input.bias = read_shadow_bias(&shadow_input.light_view_projection_matrix, shadow_input.resolution, shadow_input.depth_bias, shadow_input.normal_bias, read_shadow_filter_radius(shadow_filter));
			shadow_input.filter_settings = read_shadow_filter_settings(&shadow_input.light_view_projection_matrix, shadow_input.resolution, shadow_filter, shadow_input.light_angular_radius);
			shadow_input.character_input = shadow_input.shadow_map.as_ref().and_then(|shadow_map| read_character_shadow_input(&shadow_map.target.get(), &shadow_input.character_light_view_projection_matrix, shadow_input.depth_bias, shadow_input.normal_bias, shadow_filter, shadow_input.light_angular_radius));
		}
	}

	//==============================================================================
	/// 해 그림자 거르기 설정. (ShadowFilter, 처음 Pcf3x3, 원본 setShadowFilter)
	/// - Hard 는 비교 읽기 한 번(하드웨어 쌍선형 비교, 유니티 URP 부드러운 그림자 끔), Pcf3x3 은 3x3 PCF, Pcss16 과 Pcss32 는 PCSS(가린 것 찾기와 거르기 16, 32 탭)다.
	/// - 거르기마다 셰이더 변형이 다르다. (빛 낱말의 softShadow, shadowCompare) 처음 쓰는 거르기는 변형을 짓는 동안 기본 몸(3x3 PCF)으로 그린다.
	/// - 치우침 반지름도 거르기를 따른다. (read_shadow_filter_radius, Hard 1 텍셀, 나머지 1.5 텍셀)
	/// - PCSS 빛 크기는 ShadowMap::set_light_angular_radius 다. 점광과 스포트라이트 그림자(아틀라스)는 거르기와 상관없이 3x3 PCF 다.
	/// - 부르면 품질 항목 ShadowFilter 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `shadow_filter`: ShadowFilter.
	///
	/// # 예제
	/// 해 그림자를 PCSS 32 로
	/// ```rust,no_run
	/// use vanilla::{ShadowFilter, ToonRenderer};
	///
	/// fn use_soft_shadows(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_shadow_filter(ShadowFilter::Pcss32);
	/// 	println!("{:?}", renderer.get_shadow_filter());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_filter(&mut self, shadow_filter: ShadowFilter) {
		self.is_shadow_filter_quality_following = false;
		self.apply_shadow_filter(shadow_filter);
	}

	//==============================================================================
	/// 해 그림자 거르기 걸기. (따름을 건드리지 않는다, set_shadow_filter 와 품질 따름이 같이 쓴다)
	//==============================================================================
	fn apply_shadow_filter(&mut self, shadow_filter: ShadowFilter) {
		if shadow_filter == self.shadow_filter {
			return;
		}
		self.shadow_filter = shadow_filter;
		self.refresh_shadow_input_values();
		self.renderer.mark_frame_changed();
	}

	//==============================================================================
	/// 해 그림자 거르기 반환. (원본 getShadowFilter)
	///
	/// # 돌려줌
	/// ShadowFilter.
	//==============================================================================
	pub fn get_shadow_filter(&self) -> ShadowFilter {
		self.shadow_filter
	}

	//==============================================================================
	/// 해 그림자 받기 설정. (끄면 set_shadow 로 받은 그림자를 그대로 두고 읽지 않는다, 유니티 URP 의 Main Light Cast Shadows 끔, 원본 setShadowEnabled)
	/// - ToonDrawQueue::draw_shadows 도 이 값을 보고 드리우개 패스를 건너뛴다.
	/// - 부르면 품질 항목 ShadowEnabled 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `is_enabled`: 받을지.
	///
	/// # 예제
	/// 해 그림자 받기를 잠시 끄기
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn disable_shadows(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_shadow_enabled(false);
	/// 	println!("{}", renderer.is_shadow_enabled());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_enabled(&mut self, is_enabled: bool) {
		self.is_shadow_enabled_quality_following = false;
		self.apply_shadow_enabled(is_enabled);
	}

	//==============================================================================
	/// 해 그림자 받기 걸기. (따름을 건드리지 않는다)
	//==============================================================================
	fn apply_shadow_enabled(&mut self, is_enabled: bool) {
		if is_enabled == self.is_shadow_enabled {
			return;
		}
		self.is_shadow_enabled = is_enabled;
		self.renderer.mark_frame_changed();
	}

	//==============================================================================
	/// 해 그림자를 받는지 반환. (원본 isShadowEnabled)
	///
	/// # 돌려줌
	/// 받으면 true.
	//==============================================================================
	pub fn is_shadow_enabled(&self) -> bool {
		self.is_shadow_enabled
	}

	//==============================================================================
	/// 점광과 스포트라이트 그림자 받기 설정. (끄면 set_local_shadows 로 받은 아틀라스를 그대로 두고 읽지 않는다, 유니티 URP 의 Additional Lights Cast Shadows 끔, 원본 setLocalShadowEnabled)
	/// - ToonDrawQueue::draw_local_shadows 도 이 값을 보고 드리우개 패스를 건너뛴다.
	/// - 부르면 품질 항목 LocalShadowEnabled 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `is_enabled`: 받을지.
	///
	/// # 예제
	/// 점광 그림자 받기를 끄기
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn disable_local_shadows(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_local_shadow_enabled(false);
	/// 	println!("{}", renderer.is_local_shadow_enabled());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_local_shadow_enabled(&mut self, is_enabled: bool) {
		self.is_local_shadow_enabled_quality_following = false;
		self.apply_local_shadow_enabled(is_enabled);
	}

	//==============================================================================
	/// 점광과 스포트라이트 그림자 받기 걸기. (따름을 건드리지 않는다)
	//==============================================================================
	fn apply_local_shadow_enabled(&mut self, is_enabled: bool) {
		if is_enabled == self.is_local_shadow_enabled {
			return;
		}
		self.is_local_shadow_enabled = is_enabled;
		self.renderer.mark_frame_changed();
	}

	//==============================================================================
	/// 점광과 스포트라이트 그림자를 받는지 반환. (원본 isLocalShadowEnabled)
	///
	/// # 돌려줌
	/// 받으면 true.
	//==============================================================================
	pub fn is_local_shadow_enabled(&self) -> bool {
		self.is_local_shadow_enabled
	}

	//==============================================================================
	/// 그림자 꿰뚫음 켜고 끄기. (끄면 그리기 꼴의 shadow_extinction 을 무시하고 보통 그림자로 그린다, 원본 setShadowExtinctionEnabled)
	/// - 부르면 품질 항목 ShadowPenetration 을 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `is_enabled`: 걸지. (처음 참)
	///
	/// # 예제
	/// 품질 단계와 상관없이 그림자 꿰뚫음 끄기
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn disable_extinction(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_shadow_extinction_enabled(false);
	/// 	println!("{}", renderer.is_shadow_extinction_enabled());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_shadow_extinction_enabled(&mut self, is_enabled: bool) {
		self.is_shadow_extinction_quality_following = false;
		self.is_shadow_extinction_enabled = is_enabled;
	}

	//==============================================================================
	/// 그림자 꿰뚫음을 거는지 반환.
	///
	/// # 돌려줌
	/// 걸면 true.
	//==============================================================================
	pub fn is_shadow_extinction_enabled(&self) -> bool {
		self.is_shadow_extinction_enabled
	}

	//==============================================================================
	/// 덜어 낼 기능 설정. (원본 setFeatureQualityMask, 품질 항목 ToonFeatureMask 와 같은 값, 언리얼 r.MaterialQualityLevel 처럼 셰이더 갈래를 덜어 낸 변형으로 그린다)
	/// - 값 = 그리기 낱말 비트 x 4194304 + 빛 낱말 비트. (get_shader() 의 read_material_keyword_mask 와 read_scene_keyword_mask 로 짓는다, read_feature_quality_mask)
	/// - 덜어 낸 갈래는 그 그리기가 켜도 셰이더에서 빠진다. alphaTest 와 dissolve(녹은 자리를 버리는 문), 받는 그림자 판이 정하는 characterShadow, 해 그림자 거르기 두 비트(softShadow, shadowCompare)는 덜지 않는다.
	/// - 기대는 갈래도 같이 덜어 get_feature_quality_mask 값에 든다. (매트캡을 덜면 matcapTransform 1048576 과 matcapNormalTexture 2097152, 램프 텍스처를 덜면 rampRows 와 rampRowControl 같은)
	/// - 덜어 낸 변형을 짓는 동안(병렬 컴파일, set_async_program_build) 대신 그리는 모든 갈래를 켠 기본 몸과 점광을 넓힌 변형도 덜어 낸 갈래의 값을 꺼 올려 그 갈래가 보이지 않는다. (짓는 동안의 화면 = 다 지은 뒤의 화면)
	/// - 부르면 품질 항목 ToonFeatureMask 를 따르지 않고 이 값을 쓴다. (다시 따르게 하려면 set_quality_following)
	///
	/// # 인자
	/// - `feature_mask`: 덜어 낼 기능 비트. (0 이면 덜지 않음)
	///
	/// # 예제
	/// 매트캡과 림을 덜어 낸 변형으로 그리기
	/// ```rust,no_run
	/// use vanilla::ToonRenderer;
	///
	/// fn reduce_features(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_feature_quality_mask(ToonRenderer::read_feature_quality_mask(&["matcap", "rim"])?);
	/// 	assert_eq!(renderer.get_feature_quality_mask(), ToonRenderer::read_feature_quality_mask(&["matcap", "matcapTransform", "matcapNormalTexture", "rim", "rimLift"]).unwrap());
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_feature_quality_mask(&mut self, feature_mask: u64) {
		self.is_feature_mask_quality_following = false;
		self.apply_feature_quality_mask(feature_mask);
	}

	//==============================================================================
	/// 덜어 낼 기능 걸기. (따름을 건드리지 않는다, set_feature_quality_mask 와 품질 따름이 같이 쓴다)
	//==============================================================================
	fn apply_feature_quality_mask(&mut self, feature_mask: u64) {
		let (draw_mask, light_mask) = read_quality_feature_masks(feature_mask);
		let next_feature_mask = draw_mask as u64 * TOON_FEATURE_QUALITY_KEY_SCALE + light_mask as u64;
		if next_feature_mask == self.feature_quality_mask {
			return;
		}
		self.feature_quality_mask = next_feature_mask;
		self.quality_draw_feature_mask = draw_mask;
		self.quality_light_feature_mask = light_mask;
		self.renderer.mark_frame_changed();
	}

	//==============================================================================
	/// 덜어 낼 기능 반환. (원본 getFeatureQualityMask, 덜지 않는 갈래와 모르는 비트를 버린 값)
	///
	/// # 돌려줌
	/// 덜어 낼 기능 비트. (그리기 낱말 비트 x 4194304 + 빛 낱말 비트)
	//==============================================================================
	pub fn get_feature_quality_mask(&self) -> u64 {
		self.feature_quality_mask
	}

	//==============================================================================
	/// 기능 이름으로 덜어 낼 기능 비트 짓기. (원본 ToonRenderer.readFeatureQualityMask, 그리기 낱말과 빛 낱말 이름 어느 쪽이든, 품질 항목 ToonFeatureMask 의 값)
	///
	/// # 인자
	/// - `feature_name_list`: 기능 이름. (그리기 낱말: baseTexture, emissiveTexture, decalTexture, matcap, angelRing, shadow, normalMap, boxProjection, maskTexture, shadeColorTexture, faceShadowTexture, hairHighlight, hairShiftTexture, shadeGrade, maximumBrightness, vertexShade, sunOverride, rampRowControl, matcapTransform, matcapNormalTexture, hatching, parallax, emissionAnimation, 빛 낱말: rampTexture, shadeStops, rim, shadeRim, intensityLimit, pointSpot, pointDecay, pointRange, pointLights, specular, rampRows, specularRamp, rimShade, backlight, environmentDiffuse, lightProbeDiffuse, lightmapDiffuse, lightmapDirection, ambientOcclusionColor)
	///
	/// # 돌려줌
	/// 덜어 낼 기능 비트. (모르는 이름이면 Err)
	///
	/// # 예제
	/// 품질 설정에 툰 노멀 맵과 하이라이트 덜기 걸기
	/// ```rust
	/// use vanilla::ToonRenderer;
	///
	/// let feature_mask = ToonRenderer::read_feature_quality_mask(&["normalMap", "specular"]).unwrap();
	/// assert_eq!(feature_mask, 64 * 4194304 + 512);
	/// assert!(ToonRenderer::read_feature_quality_mask(&["unknown"]).is_err());
	/// ```
	//==============================================================================
	pub fn read_feature_quality_mask(feature_name_list: &[&str]) -> Result<u64, String> {
		let shader = read_toon_shader();
		let mut draw_mask: u32 = 0;
		let mut light_mask: u32 = 0;
		for name in feature_name_list {
			let draw_bit = shader.read_material_keyword_bit(name);
			let light_bit = shader.read_scene_keyword_bit(name);
			if draw_bit == 0 && light_bit == 0 {
				return Err(format!("ToonRenderer::read_feature_quality_mask: 알 수 없는 기능 이름 {}", name));
			}
			draw_mask |= draw_bit;
			light_mask |= light_bit;
		}
		Ok(draw_mask as u64 * TOON_FEATURE_QUALITY_KEY_SCALE + light_mask as u64)
	}

	//==============================================================================
	/// 품질 항목을 따를지 설정. (원본 setQualityFollowing, 유니티 카메라와 빛의 'Use settings from Render Pipeline Asset' 꼴)
	/// - 툰 렌더러가 따르는 항목은 ShadowEnabled, ShadowFilter, LocalShadowEnabled, ShadowPenetration(그림자 꿰뚫음), ToonFeatureMask, PointLightLimit(기본 빛 묶음, ToonLightSet::set_quality_following) 여섯이다. 다른 항목은 무시한다.
	/// - true 면 다음 begin_frame 에서 품질 설정의 지금 값을 다시 건다. false 면 지금 값을 그대로 둔다. 엔진이 없으면 따르지 않고 지금 값을 쓴다.
	///
	/// # 인자
	/// - `item`: 품질 항목. (QualityItem::ShadowEnabled, ShadowFilter, LocalShadowEnabled, ShadowPenetration, ToonFeatureMask, PointLightLimit)
	/// - `is_following`: 따를지.
	///
	/// # 예제
	/// 거르기를 품질 단계에 다시 맡기기
	/// ```rust,no_run
	/// use vanilla::{QualityItem, ShadowFilter, ToonRenderer};
	///
	/// fn follow_quality(gl: &vanilla::GlContext) -> Result<(), String> {
	/// 	let mut renderer = ToonRenderer::new(gl)?;
	/// 	renderer.set_shadow_filter(ShadowFilter::Hard);
	/// 	renderer.set_quality_following(QualityItem::ShadowFilter, true);
	/// 	println!("{}", renderer.is_quality_following(QualityItem::ShadowFilter));
	/// 	Ok(())
	/// }
	/// ```
	//==============================================================================
	pub fn set_quality_following(&mut self, item: QualityItem, is_following: bool) {
		match item {
			QualityItem::ShadowEnabled => {
				self.is_shadow_enabled_quality_following = is_following;
			}
			QualityItem::ShadowFilter => {
				self.is_shadow_filter_quality_following = is_following;
			}
			QualityItem::LocalShadowEnabled => {
				self.is_local_shadow_enabled_quality_following = is_following;
			}
			QualityItem::ShadowPenetration => {
				self.is_shadow_extinction_quality_following = is_following;
			}
			QualityItem::ToonFeatureMask => {
				self.is_feature_mask_quality_following = is_following;
			}
			QualityItem::PointLightLimit => {
				self.light_set.set_quality_following(item, is_following);
				return;
			}
			_ => {
				return;
			}
		}
		if is_following {
			self.applied_quality_change_serial = None;
		}
	}

	//==============================================================================
	/// 품질 항목을 따르는지 반환. (원본 isQualityFollowing)
	///
	/// # 인자
	/// - `item`: 품질 항목.
	///
	/// # 돌려줌
	/// 따르면 true. (툰 렌더러가 따르지 않는 항목이면 false)
	//==============================================================================
	pub fn is_quality_following(&self, item: QualityItem) -> bool {
		match item {
			QualityItem::ShadowEnabled => {
				self.is_shadow_enabled_quality_following
			}
			QualityItem::ShadowFilter => {
				self.is_shadow_filter_quality_following
			}
			QualityItem::LocalShadowEnabled => {
				self.is_local_shadow_enabled_quality_following
			}
			QualityItem::ShadowPenetration => {
				self.is_shadow_extinction_quality_following
			}
			QualityItem::ToonFeatureMask => {
				self.is_feature_mask_quality_following
			}
			QualityItem::PointLightLimit => {
				self.light_set.is_quality_following(item)
			}
			_ => {
				false
			}
		}
	}

	//==============================================================================
	/// 품질 설정 따르기. (원본 followQualitySettings, begin_frame 이 부른다, 엔진이 있고 바뀜 차례 번호가 달라졌을 때만 건다, 기본 빛 묶음의 점광 수 한도도 따르게 한다)
	//==============================================================================
	pub(crate) fn follow_quality_settings(&mut self) {
		self.light_set.follow_quality_settings();
		if !self.is_shadow_enabled_quality_following && !self.is_shadow_filter_quality_following && !self.is_local_shadow_enabled_quality_following && !self.is_shadow_extinction_quality_following && !self.is_feature_mask_quality_following {
			return;
		}
		let Some((change_serial, quality_values)) = crate::core::engine::read_global_quality_snapshot() else {
			return;
		};
		if self.applied_quality_change_serial == Some(change_serial) {
			return;
		}
		self.applied_quality_change_serial = Some(change_serial);
		if self.is_shadow_enabled_quality_following {
			self.apply_shadow_enabled(quality_values.shadow_enabled);
		}
		if self.is_shadow_filter_quality_following {
			self.apply_shadow_filter(quality_values.shadow_filter);
		}
		if self.is_local_shadow_enabled_quality_following {
			self.apply_local_shadow_enabled(quality_values.local_shadow_enabled);
		}
		if self.is_shadow_extinction_quality_following {
			self.is_shadow_extinction_enabled = quality_values.shadow_penetration;
		}
		if self.is_feature_mask_quality_following {
			self.apply_feature_quality_mask(quality_values.toon_feature_mask);
		}
	}

	//==============================================================================
	/// 받은 그림자 판의 값이 바뀌었으면 따라가기. (원본 refreshShadowInputs, begin_frame 이 부른다, 기본 빛 묶음의 장면 빛이 받는 그림자를 바꿨으면 그것을 먼저 받는다)
	/// - 판과 아틀라스의 받는 값 번호(version)를 견준다. 바뀐 것이 없으면 아무것도 하지 않는다.
	//==============================================================================
	fn refresh_shadow_inputs(&mut self) {
		let shadow_version = self.light_set.get_light_environment().get_shadow_version();
		if shadow_version != self.received_shadow_version {
			self.received_shadow_version = shadow_version;
			self.apply_shadow_input();
			self.apply_local_shadow_input();
		}
		let shadow_filter = self.shadow_filter;
		if let Some((shadow_map, strength, received_version)) = self.shadow_input.as_ref().and_then(|shadow_input| shadow_input.shadow_map.clone().map(|shadow_map| (shadow_map, shadow_input.strength, shadow_input.received_version))) {
			let is_changed = shadow_map.received.borrow().version != received_version;
			if is_changed {
				self.shadow_input = Some(ToonShadowInput::new(&shadow_map, strength, shadow_filter));
				self.renderer.mark_frame_changed();
			}
		}
		if let Some(local_shadow_input) = self.local_shadow_input.as_mut() {
			let received_version = local_shadow_input.shadow_atlas.received.borrow().version;
			if received_version != local_shadow_input.received_version {
				local_shadow_input.write_values();
				self.renderer.mark_frame_changed();
			}
		}
	}

	//==============================================================================
	/// 이번 프레임에 읽을 해 그림자. (받을 그림자가 있고 받기가 켜졌을 때, 아니면 None, 원본 readActiveShadowInput)
	//==============================================================================
	fn read_active_shadow_input(&self) -> Option<&ToonShadowInput> {
		if self.is_shadow_enabled && self.shadow_input.is_some() { self.shadow_input.as_ref() } else { self.texture_shadow_input.as_ref() }
	}

	//==============================================================================
	/// 판이 없을 때 받을 해 그림자 쓰기. (원본 writeTextureShadowInput, 깊이 텍스처와 행렬로 받은 그림자, 그림자를 받지 않으면 빈 것)
	/// - 텍스처 전체가 칸 하나다. 행렬은 이 패스의 렌더 원점을 뺀 점을 받는 것 그대로다.
	/// - 그림자를 받지 않는 그리기도 빈 것(1x1 깊이, 세기 0)을 받아 같은 프로그램으로 그린다. (그림자를 켜고 끌 때 프로그램을 새로 짓지 않는다)
	///
	/// # 인자
	/// - `shadow`: 깊이 텍스처, 빛 행렬, 텍셀 크기, 빛 각반지름. (None 이면 빈 것)
	/// - `strength`: 그림자 세기.
	//==============================================================================
	pub(crate) fn write_texture_shadow_input(&mut self, shadow: Option<(GlTexture, [f32; 16], f64, f64)>, strength: f64) {
		let is_empty = shadow.is_none();
		let (depth_texture, light_elements, texel_size, light_angular_radius) = shadow.unwrap_or((self.empty_shadow_texture, [0.0; 16], 1.0, DEFAULT_SHADOW_LIGHT_ANGULAR_RADIUS));
		let strength = if is_empty { 0.0 } else { strength };
		let is_same = self.texture_shadow_input.as_ref().is_some_and(|shadow_input| shadow_input.is_empty == is_empty && shadow_input.depth_texture == depth_texture && shadow_input.strength == strength && shadow_input.texel_size == texel_size && shadow_input.light_angular_radius == light_angular_radius && (is_empty || shadow_input.light_view_projection_matrix.elements == light_elements));
		if is_same {
			return;
		}
		self.texture_shadow_input = Some(ToonShadowInput::new_texture(depth_texture, light_elements, texel_size, light_angular_radius, strength, is_empty, self.shadow_filter));
		self.renderer.mark_frame_changed();
	}

	//==============================================================================
	/// 받은 판의 그림자 세기 바꾸기. (원본 applyShadowStrength, 판을 다시 받지 않는다)
	//==============================================================================
	pub(crate) fn apply_shadow_strength(&mut self, strength: f64) {
		if let Some(shadow_input) = self.shadow_input.as_mut().filter(|shadow_input| shadow_input.strength != strength) {
			shadow_input.strength = strength;
			self.renderer.mark_frame_changed();
		}
	}

	//==============================================================================
	/// 이번 프레임에 읽을 점광과 스포트라이트 그림자. (받을 아틀라스가 있고 받기가 켜졌을 때, 아니면 None, 원본 readActiveLocalShadowInput)
	//==============================================================================
	fn read_active_local_shadow_input(&self) -> Option<&ToonLocalShadowInput> {
		if self.is_local_shadow_enabled { self.local_shadow_input.as_ref() } else { None }
	}

	//==============================================================================
	/// 그리기가 쓰는 해 그림자 거르기 비트를 빛 낱말에 걸기. (softShadow, shadowCompare, 원본 readShadowFeatureMask)
	/// - 해 그림자를 받지 않는 그리기와 받을 그림자가 없을 때는 두 비트를 모두 켠다. (그림자 글이 돌지 않으니 열쇠를 하나로 모은다)
	/// - Hard 는 softShadow 를 끄고, PCSS 는 shadowCompare 를 끈다. (PCSS 변형에서 softShadow 는 글을 바꾸지 않아 켠다)
	/// - is_shadow_received 는 해 그림자를 받는 프레임인지다. (그리기는 받은 그림자가 있고 받기가 켜졌는지, 미리 짓기는 받기가 켜졌는지만 본다, 원본 기본값 인자)
	//==============================================================================
	pub(crate) fn read_shadow_feature_mask(&self, feature_mask: u32, light_feature_mask: u32, is_shadow_received: bool) -> u32 {
		let light_feature_mask = trim_point_light_list(light_feature_mask & !self.quality_light_feature_mask); // 품질 항목 ToonFeatureMask 가 덜어 낸 빛 갈래는 끈다.
		if feature_mask & TOON_DRAW_FEATURE_SHADOW == 0 || !is_shadow_received {
			return light_feature_mask | TOON_LIGHT_FEATURE_SHADOW_BITS;
		}
		apply_shadow_filter_feature_bits(light_feature_mask, self.shadow_filter)
	}

	//==============================================================================
	/// 해 그림자 유닛의 샘플러 객체 걸기. (PCSS 변형이면 비교를 끈 샘플러 객체, 아니면 풀어 텍스처의 비교 설정으로 읽게, 원본 bindShadowDepthSampler)
	/// - 샘플러 객체는 처음 쓸 때 짓는다. 짓지 못하면 묶지 않는다. (그 프레임 PCSS 몸의 읽기는 정의되지 않은 값이라 한 번 알린다)
	//==============================================================================
	fn bind_shadow_depth_sampler(&self, gl: &crate::GlContext, is_shadow_depth_read: bool) {
		unsafe {
			if !is_shadow_depth_read {
				gl.bind_sampler(SHADOW_TEXTURE_UNIT, None);
				return;
			}
			if self.shadow_depth_sampler.get().is_none() {
				match create_shadow_depth_sampler(gl) {
					Ok(sampler) => {
						self.shadow_depth_sampler.set(Some(sampler));
					}
					Err(error) => {
						eprintln!("[ToonRenderer] 날 깊이 샘플러 객체를 짓지 못했다: {}", error);
						return;
					}
				}
			}
			gl.bind_sampler(SHADOW_TEXTURE_UNIT, self.shadow_depth_sampler.get());
		}
	}

	//==============================================================================
	/// 머티리얼과 인스턴스 꼴의 프로그램 반환. (지은 것만, 원본 getSolidProgram(material) 들)
	///
	/// # 인자
	/// - `material`: 머티리얼. (None 이면 빈 조각)
	/// - `instance_layout`: 인스턴스 꼴. (None 이면 없음)
	/// - `kind`: 프로그램 종류. (몸, 바깥선, 그림자 깊이, 가짜 그림자, 화면 공간 앞머리 그림자)
	///
	/// # 돌려줌
	/// 그 프로그램. (아직 짓지 않았거나 짓지 못했으면 None, 몸은 머티리얼 텍스처와 모든 갈래의 내장 샘플러를 더해 TOON_MAXIMUM_SOLID_SAMPLERS 를 넘어 모든 갈래를 켠 몸을 짓지 않았어도 None)
	//==============================================================================
	pub fn get_program(&self, material: Option<&ToonMaterial>, instance_layout: Option<&ToonInstanceLayout>, kind: ToonProgramKind) -> Option<&ShaderProgram> {
		let key = (material.map(|material| material.get_id()).unwrap_or(0), instance_layout.map(|instance_layout| instance_layout.get_id()).unwrap_or(0), 0);
		if matches!(kind, ToonProgramKind::FakeShadow | ToonProgramKind::HairShadow) {
			let shadow_variant = if kind == ToonProgramKind::HairShadow { FAKE_SHADOW_VARIANT_HAIR } else { 0 };
			let fake_shadow_key = ToonRenderer::read_fake_shadow_key(&FakeShadowProgramRequest { material_base: material.map(|material| material.get_material_base()), mesh_material: None, has_vertex_color: false, instance_layout, program_slot: 0, shadow_variant });
			return self.fake_shadow_table.get(&(fake_shadow_key.0, fake_shadow_key.1, fake_shadow_key.2, shadow_variant))?.as_ref().map(|entry| &entry.program);
		}
		let program_set = self.program_set_table.get(&key)?.as_ref()?;
		Some(match kind {
			ToonProgramKind::Solid => {
				&program_set.solid.as_ref()?.program
			}
			ToonProgramKind::Outline => {
				&program_set.outline.program
			}
			ToonProgramKind::Depth => {
				&program_set.depth.program
			}
			ToonProgramKind::FakeShadow | ToonProgramKind::HairShadow => {
				return None;
			}
		})
	}

	//==============================================================================
	/// 모서리 어둠 텍스처 설정. (원본 setAmbientOcclusionTexture, ToonPostProcess::draw_ambient_occlusion 의 결과나 None, 다음 begin_frame 부터)
	/// - 텍스처를 건 동안 몸은 모서리 어둠 몸 프로그램(TOON_AMBIENT_OCCLUSION)으로 그리고, 화면 자리의 보임을 바탕빛(하늘과 땅 빛)에 곱한다.
	///   direct_lighting_strength 만큼 해, 채움빛, 점광의 확산과 반사광에도 1 - 몫 x (1 - 보임) 을 곱한다. (칸을 고른 뒤라 칸 경계는 그대로, URP 의 Direct Lighting Strength)
	///   테두리빛, 빛남, 매트캡, 천사 고리는 그대로다. 비치는 것(alpha 나 틴트 알파가 1 보다 작음)과 텍스처의 깊이와 다른 면(선의 판에 없던 것)은 곱하지 않는다.
	/// - None 이면 기본 몸 프로그램으로 돌아가 텍스처를 읽지 않는다. (끈 화면은 건 적이 없을 때와 같다)
	/// - 머티리얼 텍스처와 그 그리기가 켠 내장 샘플러에 모서리 어둠 샘플러를 더해 TOON_MAXIMUM_SOLID_SAMPLERS(16)를 넘는 그리기는 기기와 상관없이 모서리 어둠 없이 그리고 한 번 알린다.
	///
	/// # 인자
	/// - `texture`: 모서리 어둠 결과 텍스처. (r 세기를 건 보임, gba 깊이 24 비트, None 이면 끔)
	/// - `direct_lighting_strength`: 직접 빛에 미치는 몫. (0 ~ 1 로 자름, 원본 기본 0)
	//==============================================================================
	pub fn set_ambient_occlusion_texture(&mut self, texture: Option<GlTexture>, direct_lighting_strength: f64) {
		self.renderer.mark_frame_changed();
		self.ambient_occlusion_input = texture.map(|texture| ToonAmbientOcclusionInput { texture, origin: [0.0, 0.0], direct_lighting_strength: direct_lighting_strength.clamp(0.0, 1.0) });
		if self.ambient_occlusion_input.is_none() {
			self.ambient_occlusion_color = [0.0; 3];
			self.is_ambient_occlusion_multi_bounce = false;
		}
	}

	//==============================================================================
	/// 모서리 어둠의 색 설정. (원본 setAmbientOcclusionColor, PostProcessStack::set_ambient_occlusion_color, set_ambient_occlusion_multi_bounce 의 값, 그리기 줄이 걸고 푼다)
	/// - 바탕빛에 곱하는 보임 A 를 색 o 로 바꾼다. 고정 색이면 o = mix(색, 1, A), 다중 반사면 바탕색 ρ 로 o = max(A, G(A, ρ)) 다. (둘 다 주면 다중 반사)
	///   직접 빛 몫(set_ambient_occlusion_texture 의 둘째 인자)이 있으면 직접 빛에는 1 - 몫 x (1 - o) 를 곱한다. 트인 곳(A 가 1)은 그대로다.
	/// - 모서리 어둠을 읽는 몸(툰 몸과 LitMaterial)에 모두 걸린다. LitMaterial 의 간접 반사광에는 지금처럼 보임 A 를 곱한다.
	/// - 검정에 다중 반사 끔(처음 값)이면 프로그램과 화면이 그대로다. 아니면 그 셈을 넣은 몸 변형으로 그린다. (빛 기능 비트 ambientOcclusionColor)
	/// - set_ambient_occlusion_texture(None) 이면 처음 값으로 돌아간다.
	///
	/// # 인자
	/// - `color`: 다 가린 곳의 색. ([r, g, b] 선형, 채널마다 0 ~ 1 로 자른다)
	/// - `is_multi_bounce`: 바탕색으로 물드는 다중 반사로 셈할지. (원본 기본 false)
	///
	/// # 예제
	/// 가린 곳을 푸른 보랏빛으로
	/// ```rust,no_run
	/// use vanilla::{GlContext, GlTexture, ToonRenderer};
	///
	/// fn tint_occlusion(renderer: &mut ToonRenderer, occlusion_texture: GlTexture) {
	/// 	renderer.set_ambient_occlusion_texture(Some(occlusion_texture), 0.0);
	/// 	renderer.set_ambient_occlusion_color([0.2, 0.15, 0.35], false);
	/// 	assert_eq!((renderer.get_ambient_occlusion_color(), renderer.is_ambient_occlusion_multi_bounce()), ([0.2, 0.15, 0.35], false));
	/// 	renderer.set_ambient_occlusion_texture(None, 0.0);
	/// 	assert_eq!(renderer.get_ambient_occlusion_color(), [0.0; 3]);
	/// }
	/// ```
	//==============================================================================
	pub fn set_ambient_occlusion_color(&mut self, color: [f64; 3], is_multi_bounce: bool) {
		self.ambient_occlusion_color = read_ambient_occlusion_color_value(color);
		self.is_ambient_occlusion_multi_bounce = is_multi_bounce;
	}

	//==============================================================================
	/// 모서리 어둠의 색 반환. (원본 getAmbientOcclusionColor, 걸지 않았으면 검정)
	///
	/// # 돌려줌
	/// [r, g, b] 선형 색.
	//==============================================================================
	pub fn get_ambient_occlusion_color(&self) -> [f64; 3] {
		self.ambient_occlusion_color
	}

	//==============================================================================
	/// 모서리 어둠이 바탕색으로 물드는지 반환. (원본 isAmbientOcclusionMultiBounce, 다중 반사)
	///
	/// # 돌려줌
	/// set_ambient_occlusion_color 의 둘째 인자.
	//==============================================================================
	pub fn is_ambient_occlusion_multi_bounce(&self) -> bool {
		self.is_ambient_occlusion_multi_bounce
	}

	//==============================================================================
	/// 이 프레임의 몸이 모서리 어둠의 색을 받는지. (원본 isAmbientOcclusionColored, 텍스처를 걸었고 색이 검정이 아니거나 다중 반사일 때)
	//==============================================================================
	pub(crate) fn is_ambient_occlusion_colored(&self) -> bool {
		self.ambient_occlusion_input.is_some() && is_ambient_occlusion_color_used(self.ambient_occlusion_color, self.is_ambient_occlusion_multi_bounce)
	}

	//==============================================================================
	/// 모서리 어둠의 색 올리기. (원본 uploadAmbientOcclusionColor, 그 갈래를 넣은 몸만, 같은 값이면 건너뛴다)
	//==============================================================================
	fn upload_ambient_occlusion_color(&self, gl: &crate::GlContext, program: &ShaderProgram) {
		let color = self.ambient_occlusion_color;
		self.write_uniform_floats(gl, program, "ambientOcclusionColor", 4, [color[0], color[1], color[2], if self.is_ambient_occlusion_multi_bounce { 1.0 } else { 0.0 }]);
	}

	//==============================================================================
	/// 모서리 어둠 텍스처 반환. (원본 getAmbientOcclusionTexture)
	///
	/// # 돌려줌
	/// 건 텍스처. (걸지 않았으면 None)
	//==============================================================================
	pub fn get_ambient_occlusion_texture(&self) -> Option<GlTexture> {
		self.ambient_occlusion_input.as_ref().map(|ambient_occlusion_input| ambient_occlusion_input.texture)
	}

	//==============================================================================
	/// 모서리 어둠이 직접 빛에 미치는 몫 반환. (원본 getAmbientOcclusionDirectLightingStrength)
	///
	/// # 돌려줌
	/// set_ambient_occlusion_texture 의 둘째 인자. (0 ~ 1, 걸지 않았으면 0)
	//==============================================================================
	pub fn get_ambient_occlusion_direct_lighting_strength(&self) -> f64 {
		self.ambient_occlusion_input.as_ref().map(|ambient_occlusion_input| ambient_occlusion_input.direct_lighting_strength).unwrap_or(0.0)
	}

	//==============================================================================
	/// 기본 프로그램 셋 반환. (생성에서 지어 늘 있다)
	//==============================================================================
	fn read_default_program_set(&self) -> &ToonProgramSet {
		match self.program_set_table.get(&(0, 0, 0)) {
			Some(Some(program_set)) => {
				program_set
			}
			_ => {
				unreachable!("기본 프로그램은 생성에서 짓는다")
			}
		}
	}

	//==============================================================================
	/// 몸 프로그램 반환. (기본 프로그램)
	///
	/// # 돌려줌
	/// 몸 프로그램.
	//==============================================================================
	pub fn get_solid_program(&self) -> &ShaderProgram {
		// 기본 칸은 머티리얼 텍스처가 없어 모든 갈래를 켠 몸이 샘플러 한도 안이라 늘 짓는다.
		&self.read_default_program_set().solid.as_ref().expect("기본 칸은 몸을 늘 짓는다").program
	}

	//==============================================================================
	/// 바깥선 프로그램 반환. (기본 프로그램)
	///
	/// # 돌려줌
	/// 바깥선 프로그램.
	//==============================================================================
	pub fn get_outline_program(&self) -> &ShaderProgram {
		&self.read_default_program_set().outline.program
	}

	//==============================================================================
	/// 그림자 깊이 프로그램 반환. (기본 프로그램)
	///
	/// # 돌려줌
	/// 그림자 깊이 프로그램.
	//==============================================================================
	pub fn get_depth_program(&self) -> &ShaderProgram {
		&self.read_default_program_set().depth.program
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::base::vector3::Vector3;
	use crate::graphics3d::renderer3d::{extract_frustum_planes, read_camera_roll, read_frame_camera};
	use crate::graphics3d::toon::meshbuilder::{ToonMeshArrays, SKIN_FLOAT_COUNT, VERTEX_FLOAT_COUNT};

	//==============================================================================
	/// 모형을 짓다 버퍼나 버텍스 어레이에서 실패하면 그때까지 지은 GL 객체를 모두 지우고 None. (몸, 뼈대, UV, 바깥선, 바깥선 뼈대가 다 있는 모형, 가짜 GL)
	//==============================================================================
	#[cfg(not(target_arch = "wasm32"))]
	#[test]
	fn failed_mesh_creation_deletes_created_objects() {
		use crate::core::imagetexturecache::fake_gl::{self, FakeGlObject};
		let arrays = ToonMeshArrays {
			vertex_data: vec![0.0; VERTEX_FLOAT_COUNT * 3],
			index_data: vec![0, 1, 2],
			outline_vertex_data: vec![0.0; 9],
			outline_index_data: vec![0, 1, 2],
			skin_data: vec![0.0; SKIN_FLOAT_COUNT * 3],
			outline_skin_data: vec![0.0; SKIN_FLOAT_COUNT * 3],
			uv_data: vec![0.0; 6],
			..ToonMeshArrays::default()
		};
		// 색인 버퍼를 올릴 때 장치가 쓰는 버텍스 어레이 하나는 컨텍스트가 사는 동안 남는다. 미리 짓게 하고 센 수에서 뺀다.
		let create_context = || {
			let gl = fake_gl::create_context();
			gl.delete_device_buffer(Renderer3D::create_index_buffer(&gl, &[0]).expect("색인"));
			assert_eq!(fake_gl::get_live_count(FakeGlObject::VertexArray), 1);
			gl
		};
		let read_vertex_array_count = || fake_gl::get_live_count(FakeGlObject::VertexArray) - 1;
		// 다 지으면 버퍼 일곱(인스턴스, 몸, 뼈대, UV, 몸 번호, 바깥선, 바깥선 뼈대, 바깥선 번호 가운데 인스턴스 뺀 것은 buffer_list)과 버텍스 어레이 둘.
		let gl = create_context();
		let mesh = Renderer3D::create_mesh_objects(&gl, &arrays).expect("mesh");
		assert_eq!(fake_gl::get_live_count(FakeGlObject::Buffer), 8);
		assert_eq!(read_vertex_array_count(), 2);
		assert_eq!(mesh.buffer_list.len(), 7);
		assert!(mesh.outline_vertex_array.is_some());
		for success_count in 0..8 {
			let gl = create_context();
			fake_gl::fail_after(FakeGlObject::Buffer, success_count);
			assert!(Renderer3D::create_mesh_objects(&gl, &arrays).is_none());
			assert_eq!(fake_gl::get_live_count(FakeGlObject::Buffer), 0);
			assert_eq!(read_vertex_array_count(), 0);
		}
		for success_count in 0..2 {
			let gl = create_context();
			fake_gl::fail_after(FakeGlObject::VertexArray, success_count);
			assert!(Renderer3D::create_mesh_objects(&gl, &arrays).is_none());
			assert_eq!(fake_gl::get_live_count(FakeGlObject::Buffer), 0);
			assert_eq!(read_vertex_array_count(), 0);
		}
	}

	//==============================================================================
	/// 해 그림자 치우침 셈이 원본 readShadowBias 와 비트까지 같다. (직교 빛 행렬, 돌린 빛 행렬, 값은 원본을 node 로 돌려 얻음)
	//==============================================================================
	#[test]
	fn shadow_bias_matches_original() {
		let orthographic_matrix = Matrix4::create_orthographic(-40.0, 40.0, -40.0, 40.0, 1.0, 100.0);
		assert_eq!(read_shadow_bias(&orthographic_matrix, 512, 1.0, 1.0, read_shadow_filter_radius(ShadowFilter::Pcf3x3)), [0.002367424204942037, 0.2343749965075404, 0.003945707008236728, 10.0]);
		assert_eq!(read_shadow_bias(&orthographic_matrix, 2048, 0.5, 2.0, read_shadow_filter_radius(ShadowFilter::Pcf3x3)), [0.00029592802561775465, 0.1171874982537702, 0.000986426752059182, 10.0]);
		let mut light_matrix = Matrix4::create_orthographic(-8.0, 8.0, -8.0, 8.0, 1.0, 100.0);
		light_matrix.multiply(&Matrix4::create_look_at(Vector3::create(5.0, 50.0, 15.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0)));
		assert_eq!(read_shadow_bias(&light_matrix, 2048, 1.0, 1.0, read_shadow_filter_radius(ShadowFilter::Pcf3x3)), [0.00011837121009714387, 0.011718749747447212, 0.00019728535016190642, 10.0]);
	}

	//==============================================================================
	/// 모형 행렬의 가장 큰 크기가 원본 readMaximumScale(Math.hypot)과 비트까지 같다. (제곱 합의 제곱근과 끝자리가 갈리는 축, 값은 원본을 node 로 돌려 얻음)
	//==============================================================================
	#[test]
	fn maximum_scale_matches_original_hypot() {
		let mut matrix = Matrix4::create_identity();
		matrix.elements[0] = -1.630171298980713;
		matrix.elements[1] = 0.8789288401603699;
		matrix.elements[2] = -0.4209398627281189;
		assert_eq!(read_maximum_scale(&matrix), 1.8992537318956846);
	}

	//==============================================================================
	/// 카메라 기울임을 되돌리는 각과 껍데기 바깥선에 곱할 해의 색 보기. (기운 카메라, 바로 아래를 볼 때 0, 세기 1 이상이면 세기로 나눔)
	//==============================================================================
	#[test]
	fn camera_roll_matches_tilted_camera() {
		let roll = 0.3f64;
		let rotation = [roll.cos(), -roll.sin(), 0.0, roll.sin(), roll.cos(), 0.0, 0.0, 0.0, 1.0].map(|value: f64| value as f32);
		assert!((read_camera_roll(&rotation, false) + roll).abs() < 0.0001);
		assert!(read_camera_roll(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], false).abs() < 0.0001);
		assert_eq!(read_camera_roll(&[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0], false), 0.0);
		let outline_color = read_outline_light_color([2.0, 2.0, 2.0]);
		assert!((outline_color[0] - 1.0).abs() < 0.0001);
		assert_eq!(read_outline_light_color([0.5, 0.4, 0.3]), [0.5, 0.4, 0.3]);
	}

	//==============================================================================
	/// UV 와 2 번 UV 를 점마다 넷으로 섞고, 2 번 UV 가 없으면 둘 그대로인지.
	//==============================================================================
	#[test]
	fn uv_data_mixes_second_uv() {
		let uv_data = [0.0, 0.0, 1.0, 0.0, 1.0, 1.0];
		let uv1_data = [0.5, 0.5, 0.6, 0.5, 0.6, 0.6];
		let data = read_uv_data(&uv_data, Some(&uv1_data), 3);
		assert_eq!(data.len(), 12);
		assert_eq!(data[2], 0.5);
		assert_eq!(data[7], 0.5);
		assert_eq!(read_uv_data(&uv_data, None, 2), vec![0.0, 0.0, 1.0, 0.0]);
	}

	//==============================================================================
	/// 절두체가 가운데 구는 남기고 카메라 뒤와 옆으로 먼 구는 거르는지.
	//==============================================================================
	#[test]
	fn frustum_keeps_center_and_drops_behind() {
		let view_matrix = Matrix4::create_look_at(Vector3::create(0.0, 0.0, 10.0), Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		let mut view_projection_matrix = Matrix4::create_perspective(0.8, 1.0, 0.1, 100.0);
		view_projection_matrix.multiply(&view_matrix);
		let planes = extract_frustum_planes(&view_projection_matrix);
		let is_inside = |point: [f64; 3], radius: f64| planes.iter().all(|plane| plane[0] * point[0] + plane[1] * point[1] + plane[2] * point[2] + plane[3] >= -radius);
		assert!(is_inside([0.0, 0.0, 0.0], 1.0));
		assert!(!is_inside([0.0, 0.0, 20.0], 1.0));
		assert!(!is_inside([50.0, 0.0, 0.0], 1.0));
		assert!(is_inside([5.0, 0.0, 0.0], 2.0));
	}

	//==============================================================================
	/// 보기와 투영에서 눈의 자리, 거울에 비친 것, 직교의 보는 방향을 읽는지.
	//==============================================================================
	#[test]
	fn frame_camera_reads_eye_and_mirror() {
		let eye = Vector3::create(1.0, 2.0, 8.0);
		let view_matrix = Matrix4::create_look_at(eye, Vector3::create(0.0, 0.0, 0.0), Vector3::create(0.0, 1.0, 0.0));
		let mut view_projection_matrix = Matrix4::create_perspective(0.8, 1.5, 0.1, 100.0);
		view_projection_matrix.multiply(&view_matrix);
		let frame_camera = read_frame_camera(&view_projection_matrix);
		assert!(!frame_camera.is_mirrored);
		assert!((frame_camera.position[0] - 1.0).abs() < 1e-3 && (frame_camera.position[1] - 2.0).abs() < 1e-3 && (frame_camera.position[2] - 8.0).abs() < 1e-3);
		assert_eq!(frame_camera.position[3], 1.0);
		let mut mirrored_matrix = view_projection_matrix;
		mirrored_matrix.multiply(&create_reflection_matrix([0.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
		assert!(read_frame_camera(&mirrored_matrix).is_mirrored);
		let mut orthographic_matrix = Matrix4::create_identity();
		orthographic_matrix.elements[10] = -1.0;
		let orthographic_camera = read_frame_camera(&orthographic_matrix);
		assert_eq!(orthographic_camera.position[3], 0.0);
		assert!((orthographic_camera.forward[2] + 1.0).abs() < 1e-6);
	}

	//==============================================================================
	/// 평면에 비친 행렬의 행렬식이 음수이고 점을 평면 건너로 옮기는지.
	//==============================================================================
	#[test]
	fn reflection_matrix_flips_winding() {
		let reflection_matrix = create_reflection_matrix([0.0, 1.0, 0.0], [0.0, 1.0, 0.0]);
		assert!(read_matrix_determinant(&reflection_matrix) < 0.0);
		let point = reflection_matrix.transform_point(0.5, 3.0, -2.0);
		assert!((point.x - 0.5).abs() < 1e-6 && (point.y + 1.0).abs() < 1e-6 && (point.z + 2.0).abs() < 1e-6);
	}

	//==============================================================================
	/// 머티리얼 조각과 인스턴스 꼴의 어트리뷰트가 소스와 어트리뷰트 자리에 들어가는지.
	//==============================================================================
	#[test]
	fn material_sources_insert_chunks_and_instance_attributes() {
		let material = ToonMaterial::new(ToonMaterialChunks { name: String::from("test"), uniform_chunk: String::from("uniform float markValue;\n"), surface_chunk: String::from("void applySurface(inout ToonSurface surface) {\n\tsurface.alpha *= markValue;\n}\n"), ..ToonMaterialChunks::default() });
		let instance_layout = ToonInstanceLayout::new(&[("instanceOffset", 3)]).unwrap();
		let sources = compose_toon_program_sources(Some(&material), Some(&instance_layout), false, ColorSpace::Gamma, &[], false);
		assert!(sources.solid_fragment_shader.contains("uniform float markValue;"));
		assert!(sources.solid_fragment_shader.contains("surface.alpha *= markValue;"));
		assert!(sources.solid_fragment_shader.contains(DEFAULT_LIGHT_CHUNK));
		assert!(sources.solid_vertex_shader.contains("in vec3 instanceOffset;"));
		assert!(sources.depth_vertex_shader.contains(DEFAULT_VERTEX_CHUNK));
		assert!(sources.attribute_locations.contains(&(String::from("instanceOffset"), 13)));
		let default_sources = compose_toon_program_sources(None, None, false, ColorSpace::Gamma, &[], false);
		assert!(default_sources.solid_fragment_shader.contains(DEFAULT_SURFACE_CHUNK));
		assert_eq!(default_sources.attribute_locations.len(), TOON_ATTRIBUTE_LOCATIONS.len());
	}
	//==============================================================================
	/// 기능 갈래를 지운 소스는 TOON_NO_* 정의가 머리에 붙고, 갈래를 지우지 않으면 기본 소스와 같고, 모르는 이름은 패닉하고, 기능 갈래 글과 이름 목록은 원본과 글자까지 같다.
	//==============================================================================
	#[test]
	fn disabled_features_define_toon_no_and_match_original() {
		let default_sources = compose_toon_program_sources(None, None, false, ColorSpace::Gamma, &[], false);
		assert!(!default_sources.solid_fragment_shader.contains("#define TOON_NO_"));
		assert!(default_sources.solid_fragment_shader.contains("#define TOON_USES_BASE_TEXTURE (textureEnabled.x > 0.5)"));
		let reduced_sources = compose_toon_program_sources(None, None, true, ColorSpace::Linear, &["matcap", "shadow"], false);
		assert!(reduced_sources.solid_fragment_shader.starts_with("#version 300 es\n#define VANILLA_COLOR_SPACE_LINEAR 1\n#define TOON_AMBIENT_OCCLUSION\n#define TOON_NO_MATCAP\n#define TOON_NO_SHADOW\n"));
		assert_eq!(reduced_sources.solid_vertex_shader, compose_toon_program_sources(None, None, true, ColorSpace::Linear, &[], false).solid_vertex_shader);
		let path = std::env::var("VANILLA_JS_PATH").unwrap_or_else(|_| format!("{}/../vanilla.js", env!("CARGO_MANIFEST_DIR")));
		let Ok(original) = std::fs::read_to_string(format!("{}/src/graphics3d/toon/toonrenderer.js", path)) else {
			println!("(원본 저장소가 없어 기능 갈래 글자 견주기는 건너뜀)");
			return;
		};
		let start = original.find("const SOLID_FEATURE_CHUNK = `").expect("원본 기능 갈래 글") + "const SOLID_FEATURE_CHUNK = `".len();
		let chunk = &original[start..start + original[start..].find("`;").expect("원본 기능 갈래 글 끝")];
		assert_eq!(chunk, solid_feature_chunk!());
		let list_start = original.find("const TOON_FEATURE_DEFINE_LIST = [").expect("원본 이름 목록") + "const TOON_FEATURE_DEFINE_LIST = [".len();
		let list_text = &original[list_start..list_start + original[list_start..].find("];").expect("원본 이름 목록 끝")];
		let original_names: Vec<String> = list_text.split(',').map(|name| name.trim().trim_matches('"').to_string()).collect();
		assert_eq!(original_names, TOON_FEATURE_DEFINE_LIST.iter().map(|name| name.to_string()).collect::<Vec<String>>());
		let table_start = original.find("const TOON_FEATURE_DEFINE_TABLE = { ").expect("원본 정의 표") + "const TOON_FEATURE_DEFINE_TABLE = { ".len();
		let table_text = &original[table_start..table_start + original[table_start..].find(" };").expect("원본 정의 표 끝")];
		let rust_table: Vec<String> = TOON_FEATURE_DEFINE_TABLE.iter().map(|(name, define)| format!("{}: \"{}\"", name, define)).collect();
		assert_eq!(table_text, rust_table.join(", "));
		// 두 낱말의 이름 목록도 원본과 글자까지 같고, 둘을 합치면 지울 갈래 이름 전부다.
		for (head, rust_list) in [("const TOON_DRAW_FEATURE_LIST = [", TOON_DRAW_FEATURE_LIST.to_vec()), ("const TOON_LIGHT_FEATURE_LIST = [", TOON_LIGHT_FEATURE_LIST.to_vec()), ("const TOON_ADDED_FEATURE_LIST = [", TOON_ADDED_FEATURE_LIST.to_vec())] {
			let word_start = original.find(head).expect("원본 낱말 이름 목록") + head.len();
			let word_text = &original[word_start..word_start + original[word_start..].find("];").expect("원본 낱말 이름 목록 끝")];
			let word_names: Vec<String> = word_text.split(',').map(|name| name.trim().trim_matches('"').to_string()).collect();
			assert_eq!(word_names, rust_list.iter().map(|name| name.to_string()).collect::<Vec<String>>());
		}
		// 더하는 갈래는 지울 갈래가 아니다. (TOON_NO_ 정의가 없다)
		let mut word_names: Vec<&str> = TOON_DRAW_FEATURE_LIST.iter().chain(TOON_LIGHT_FEATURE_LIST.iter()).copied().filter(|name| !TOON_ADDED_FEATURE_LIST.contains(name)).collect();
		let mut define_names: Vec<&str> = TOON_FEATURE_DEFINE_LIST.to_vec();
		word_names.sort();
		define_names.sort();
		assert_eq!(word_names, define_names);
		// 더하는 갈래는 두 낱말 목록의 끝에 있다. (그리기 쪽은 TOON_DRAW_FEATURE_LIST 의 끝, 빛 쪽은 TOON_LIGHT_FEATURE_LIST 의 끝)
		let draw_added_names: Vec<&str> = TOON_ADDED_FEATURE_LIST.iter().copied().filter(|name| TOON_DRAW_FEATURE_LIST.contains(name)).collect();
		let light_added_names: Vec<&str> = TOON_ADDED_FEATURE_LIST.iter().copied().filter(|name| TOON_LIGHT_FEATURE_LIST.contains(name)).collect();
		assert_eq!(draw_added_names.len() + light_added_names.len(), TOON_ADDED_FEATURE_LIST.len());
		assert_eq!(TOON_DRAW_FEATURE_ALL, (1 << (TOON_DRAW_FEATURE_LIST.len() - draw_added_names.len())) - 1);
		assert_eq!(&TOON_DRAW_FEATURE_LIST[TOON_DRAW_FEATURE_LIST.len() - draw_added_names.len()..], &draw_added_names[..]);
		assert_eq!(TOON_LIGHT_FEATURE_ALL, (1 << (TOON_LIGHT_FEATURE_LIST.len() - light_added_names.len())) - 1);
		assert_eq!(&TOON_LIGHT_FEATURE_LIST[TOON_LIGHT_FEATURE_LIST.len() - light_added_names.len()..], &light_added_names[..]);
		// 그리기 갈래 비트는 툰 셰이더가 남긴 비트(프로그램 칸)를 건너뛰고 주는 비트와 같다. (원본 TOON_DRAW_FEATURE_BIT_LIST)
		let toon_shader = read_toon_shader();
		assert_eq!(toon_shader.get_reserved_material_keyword_mask(), TOON_PROGRAM_SLOT_BITS);
		assert_eq!(toon_shader.get_full_material_keyword_mask(), TOON_DRAW_FEATURE_ALL | TOON_DRAW_FEATURE_ADDED);
		assert_eq!(toon_shader.read_material_keyword_bit("shadeGrade"), TOON_DRAW_FEATURE_SHADE_GRADE);
		assert_eq!(toon_shader.read_material_keyword_bit("maximumBrightness"), TOON_DRAW_FEATURE_MAXIMUM_BRIGHTNESS);
		assert_eq!(toon_shader.read_material_keyword_bit("vertexShade"), TOON_DRAW_FEATURE_VERTEX_SHADE);
		assert_eq!(toon_shader.read_material_keyword_bit("sunOverride"), TOON_DRAW_FEATURE_SUN_OVERRIDE);
		assert_eq!(toon_shader.get_full_scene_keyword_mask(), TOON_LIGHT_FEATURE_ALL | TOON_LIGHT_FEATURE_ADDED);
		for (index, name) in TOON_DRAW_FEATURE_LIST.iter().enumerate() {
			assert_eq!(toon_shader.read_material_keyword_bit(name), TOON_DRAW_FEATURE_BIT_LIST[index], "{}", name);
		}
		assert_eq!(TOON_DRAW_FEATURE_ALL & TOON_PROGRAM_SLOT_BITS, 0);
		assert!(TOON_DRAW_FEATURE_MORPH > TOON_DRAW_FEATURE_ALL);
		// 지울 갈래는 낱말과 상관없이 예전 차례다. (셰이더 글이 바이트까지 같다)
		assert_eq!(ToonRenderer::read_disabled_features(TOON_DRAW_FEATURE_ALL ^ TOON_DRAW_FEATURE_SHADOW, TOON_LIGHT_FEATURE_ALL ^ TOON_LIGHT_FEATURE_RIM), vec!["rim", "shadow"]);
		assert_eq!(ToonRenderer::read_disabled_features(0, 0), TOON_FEATURE_DEFINE_LIST.to_vec());
		assert!(ToonRenderer::read_disabled_features(TOON_DRAW_FEATURE_ALL | TOON_DRAW_FEATURE_MORPH, TOON_LIGHT_FEATURE_ALL).is_empty());
		// 더하는 갈래: 켜면 기본 몸이 아니고, 끄면 지울 갈래도 없다. 소스는 켤 때만 그 글을 넣는다.
		assert!(is_full_feature_mask(TOON_DRAW_FEATURE_ALL, TOON_LIGHT_FEATURE_ALL));
		assert!(!is_full_feature_mask(TOON_DRAW_FEATURE_ALL | TOON_DRAW_FEATURE_SHADE_GRADE, TOON_LIGHT_FEATURE_ALL));
		assert!(ToonRenderer::read_disabled_features(TOON_DRAW_FEATURE_ALL | TOON_DRAW_FEATURE_ADDED, TOON_LIGHT_FEATURE_ALL).is_empty());
		let graded = compose_toon_program_sources_with_enabled_features(None, None, false, ColorSpace::Gamma, &[], false, false, &["shadeGrade"]);
		assert!(graded.solid_fragment_shader.contains("surface.shadeOffset += (maskTexel.a * 2.0 - 1.0) * normalSettings.w;"));
		assert_eq!(graded.solid_fragment_shader.replace(TOON_ADDED_FEATURE_GLSL_TABLE[0].2, TOON_ADDED_FEATURE_GLSL_TABLE[0].1), default_sources.solid_fragment_shader);
		let removed = compose_toon_program_sources_with_enabled_features(None, None, false, ColorSpace::Gamma, &["shadeGrade"], false, false, &["shadeGrade"]);
		assert_eq!(removed.solid_fragment_shader, default_sources.solid_fragment_shader);
	}

	//==============================================================================
	/// 바깥선 갈래: 끄면 바깥선 소스가 그대로이고, 켠 갈래만 바깥선 소스에 들어가며 몸과 그림자 깊이 소스는 그대로이고, 낱말 비트와 이름 목록은 원본과 같다.
	//==============================================================================
	#[test]
	fn outline_features_insert_only_when_enabled_and_match_original() {
		let default_sources = compose_toon_program_sources_with_enabled_features(None, None, false, ColorSpace::Gamma, &[], false, false, &[]);
		let plain = compose_toon_program_sources_with_outline_features(None, None, false, ColorSpace::Gamma, &[], false, false, &[], &[]);
		assert_eq!(plain.outline_vertex_shader, default_sources.outline_vertex_shader);
		assert_eq!(plain.outline_fragment_shader, default_sources.outline_fragment_shader);
		let all = compose_toon_program_sources_with_outline_features(None, None, false, ColorSpace::Gamma, &[], false, false, &[], &TOON_OUTLINE_FEATURE_LIST);
		assert_ne!(all.outline_vertex_shader, default_sources.outline_vertex_shader);
		assert_eq!(all.solid_vertex_shader, default_sources.solid_vertex_shader);
		assert_eq!(all.solid_fragment_shader, default_sources.solid_fragment_shader);
		assert_eq!(all.depth_vertex_shader, default_sources.depth_vertex_shader);
		for name in ["uniform sampler2D outlineWidthTexture;", "uniform sampler2D baseColorTexture;", "vec4 outlineSettings;"] {
			assert!(all.outline_vertex_shader.contains(name) || all.outline_fragment_shader.contains(name), "{}", name);
		}
		// 바깥선 패스의 재질 낱말 자리가 바깥선 낱말이다. (없으면 기본 바깥선)
		let toon_shader = read_toon_shader();
		let request = ShaderProgramRequest { pass: Some(ShaderPass::Outline), material_keyword_mask: Some(TOON_OUTLINE_FEATURE_WIDTH_TEXTURE | TOON_OUTLINE_FEATURE_VERTEX_DEPTH), color_space: Some(ColorSpace::Gamma), ..ShaderProgramRequest::default() };
		let requested = toon_shader.read_program_sources(&request).expect("바깥선 소스");
		let composed = compose_toon_program_sources_with_outline_features(None, None, false, ColorSpace::Gamma, &[], false, false, &[], &["outlineVertexDepth", "outlineWidthTexture"]);
		assert_eq!(requested.vertex_shader, composed.outline_vertex_shader);
		assert_eq!(ToonRenderer::read_outline_program_sources(None, None, ColorSpace::Gamma, false, false, 0).0, default_sources.outline_vertex_shader);
		assert_eq!(TOON_OUTLINE_FEATURE_BIT_LIST, [1, 2, 4, 8, 16, 32]);
		let result = std::panic::catch_unwind(|| compose_toon_program_sources_with_outline_features(None, None, false, ColorSpace::Gamma, &[], false, false, &[], &["outlineDissolve"]));
		assert!(result.is_err());
		let path = std::env::var("VANILLA_JS_PATH").unwrap_or_else(|_| format!("{}/../vanilla.js", env!("CARGO_MANIFEST_DIR")));
		let Ok(original) = std::fs::read_to_string(format!("{}/src/graphics3d/toon/toonrenderer.js", path)) else {
			println!("(원본 저장소가 없어 바깥선 갈래 이름 견주기는 건너뜀)");
			return;
		};
		let head = "const TOON_OUTLINE_FEATURE_LIST = [";
		let start = original.find(head).expect("원본 바깥선 갈래 목록") + head.len();
		let text = &original[start..start + original[start..].find("];").expect("원본 바깥선 갈래 목록 끝")];
		let original_names: Vec<String> = text.split(',').map(|name| name.trim().trim_matches('"').to_string()).collect();
		assert_eq!(original_names, TOON_OUTLINE_FEATURE_LIST.iter().map(|name| name.to_string()).collect::<Vec<String>>());
		for (name, bit) in TOON_OUTLINE_FEATURE_LIST.iter().zip(TOON_OUTLINE_FEATURE_BIT_LIST.iter()) {
			let constant = format!("const TOON_OUTLINE_FEATURE_{} = {};", name.trim_start_matches("outline").chars().fold(String::new(), |mut text, character| {
				if character.is_uppercase() && !text.is_empty() {
					text.push('_');
				}
				text.push(character.to_ascii_uppercase());
				text
			}), bit);
			assert!(original.contains(&constant), "{}", constant);
		}
	}

	//==============================================================================
	/// 알파 시험 그림자 깊이 셰이더와 재질 블록 선언은 원본과 글자까지 같다. 알파 시험 소스는 알파 시험 없는 깊이 소스와 다르고, 알파 시험 없는 깊이 소스에는 discard 가 없다.
	//==============================================================================
	#[test]
	fn depth_alpha_test_shaders_match_original() {
		let sources = compose_toon_program_sources(None, None, false, ColorSpace::Gamma, &[], false);
		assert!(sources.depth_alpha_test_fragment_shader.contains("discard"));
		assert!(!sources.depth_fragment_shader.contains("discard"));
		assert_ne!(sources.depth_alpha_test_vertex_shader, sources.depth_vertex_shader);
		assert!(sources.depth_alpha_test_fragment_shader.contains(material_block_chunk!()));
		let path = std::env::var("VANILLA_JS_PATH").unwrap_or_else(|_| format!("{}/../vanilla.js", env!("CARGO_MANIFEST_DIR")));
		let Ok(original) = std::fs::read_to_string(format!("{}/src/graphics3d/toon/toonrenderer.js", path)) else {
			println!("(원본 저장소가 없어 알파 시험 그림자 깊이 글자 견주기는 건너뜀)");
			return;
		};
		let read_template = |head: &str| -> Option<String> {
			let start = original.find(head)? + head.len();
			Some(original[start..start + original[start..].find("`;")?].to_string())
		};
		let Some(material_block) = read_template("const MATERIAL_BLOCK_CHUNK = `") else {
			println!("(원본이 알파 시험 그림자 깊이보다 옛 판이라 글자 견주기는 건너뜀)");
			return;
		};
		assert_eq!(material_block, material_block_chunk!());
		assert_eq!(read_template("const DEPTH_ALPHA_TEST_VERTEX_BODY = `").expect("원본 알파 시험 정점 글"), DEPTH_ALPHA_TEST_VERTEX_BODY);
		let fragment = read_template("const DEPTH_ALPHA_TEST_FRAGMENT_SHADER = `").expect("원본 알파 시험 조각 글").replace("${MATERIAL_BLOCK_CHUNK}", &material_block);
		assert_eq!(fragment, DEPTH_ALPHA_TEST_FRAGMENT_SHADER);
	}

	//==============================================================================
	/// 모르는 기능 갈래 이름은 패닉한다. (원본은 던진다)
	//==============================================================================
	#[test]
	#[should_panic(expected = "unknown toon shader feature")]
	fn unknown_disabled_feature_panics() {
		compose_toon_program_sources(None, None, false, ColorSpace::Gamma, &["noSuchFeature"], false);
	}

	//==============================================================================
	/// 프레임 값은 프레임 블록 ToonFrame(std140, 176 float)으로만 올린다. 세 프로그램의 정점 셰이더와 몸, 바깥선 조각 셰이더가 같은 선언을 쓰고, 선언은 원본과 글자까지 같다. (원본 jsubo 의 FRAME_BLOCK_CHUNK)
	//==============================================================================
	#[test]
	fn frame_values_are_declared_in_frame_block_like_original() {
		let sources = compose_toon_program_sources(None, None, false, ColorSpace::Gamma, &[], false);
		let block_head = "layout(std140) uniform ToonFrame {\n\tmat4 viewProjectionMatrix;\n\tmat4 lightViewProjectionMatrix;\n";
		for source in [&sources.solid_vertex_shader, &sources.solid_fragment_shader, &sources.outline_vertex_shader, &sources.outline_fragment_shader, &sources.depth_vertex_shader] {
			assert!(source.contains(block_head));
		}
		assert!(!sources.depth_fragment_shader.contains("ToonFrame"));
		for name in ["viewProjectionMatrix", "cameraPosition", "cameraForward", "hdrOutput", "viewRotation", "outlineDistanceScale", "outlineFadeDistance", "shadowEnabled", "shadowStrength", "shadowTexelSize", "shadowBias", "lightViewProjectionMatrix", "cameraRoll", "localShadowAtlas", "pointLightShadowSlots"] {
			for source in [&sources.solid_vertex_shader, &sources.solid_fragment_shader, &sources.outline_vertex_shader, &sources.outline_fragment_shader, &sources.depth_vertex_shader] {
				assert!(!source.lines().any(|line| line.starts_with("uniform ") && line.contains(&format!(" {}", name)) && line.trim_end().ends_with(&format!("{};", name)) ), "{} 는 블록 밖 유니폼이면 안 됨", name);
			}
		}
		let ambient_sources = compose_toon_program_sources(None, None, true, ColorSpace::Gamma, &[], false);
		assert!(!ambient_sources.solid_fragment_shader.contains("uniform vec2 ambientOcclusionOrigin;"));
		let path = std::env::var("VANILLA_JS_PATH").unwrap_or_else(|_| format!("{}/../vanilla.js", env!("CARGO_MANIFEST_DIR")));
		let Ok(original) = std::fs::read_to_string(format!("{}/src/graphics3d/toon/toonrenderer.js", path)) else {
			println!("(원본 저장소가 없어 블록 선언 글자 견주기는 건너뜀)");
			return;
		};
		let start = original.find("const FRAME_BLOCK_CHUNK = `").expect("원본 블록") + "const FRAME_BLOCK_CHUNK = `".len();
		let chunk = &original[start..start + original[start..].find("`;").expect("원본 블록 끝")];
		assert_eq!(chunk, FRAME_BLOCK_CHUNK);
		assert!(FRAME_BLOCK_CHUNK.contains("float ambientOcclusionDirectLightingStrength;"));
		assert_eq!(FRAME_BLOCK_FLOAT_COUNT, 176);
		assert_eq!(FRAME_BLOCK_BINDING, 2);
	}
}
