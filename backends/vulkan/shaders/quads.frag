#version 450
//==============================================================================
// 장치가 스스로 그리는 네모의 조각 셰이더. (옮기기, 풀기, 밉맵, 패스 가운데의 비우기)
// - 실행 중에 짓지 않는다. build.sh 가 갈래(KIND)마다 SPIR-V 하나를 짓고, 크레이트가 그 바이트를 품는다. 이 글을 고치면 build.sh 를 다시 돌린다.
// - 읽는 것은 모두 집합 2 의 0 번이다. 한 장만 보는 보기이고, 멀티샘플은 첫 표본만 읽는다. 스텐실의 값은 첫 성분에 있다.
// - 가까운 텍셀과 선형은 샘플러가 가른다.
//==============================================================================
#define COPY_FLOAT 1
#define COPY_VOLUME 2
#define COPY_INTEGER 3
#define COPY_DEPTH 4
#define RESOLVE_DEPTH 5
#define COPY_STENCIL_BIT 6
#define RESOLVE_STENCIL_BIT 7
#define CLEAR_FLOAT 8
#define CLEAR_INTEGER 9

layout(push_constant) uniform QuadValues {
	vec4 targetRect;
	vec4 sourceRect;
	vec2 targetSize;
	float depthValue;
	uint choice;
	vec4 clearColor;
};
layout(location = 0) in vec2 coordinate;

#if KIND == COPY_FLOAT || KIND == COPY_DEPTH
layout(set = 2, binding = 0) uniform sampler2D sourceImage;
#elif KIND == COPY_VOLUME
layout(set = 2, binding = 0) uniform sampler3D sourceImage;
#elif KIND == COPY_INTEGER || KIND == COPY_STENCIL_BIT
layout(set = 2, binding = 0) uniform usampler2D sourceImage;
#elif KIND == RESOLVE_DEPTH
layout(set = 2, binding = 0) uniform sampler2DMS sourceImage;
#elif KIND == RESOLVE_STENCIL_BIT
layout(set = 2, binding = 0) uniform usampler2DMS sourceImage;
#endif

#if KIND == COPY_FLOAT || KIND == COPY_VOLUME || KIND == CLEAR_FLOAT
layout(location = 0) out vec4 color;
#elif KIND == COPY_INTEGER || KIND == CLEAR_INTEGER
layout(location = 0) out uvec4 color;
#endif

#if KIND == COPY_INTEGER || KIND == COPY_DEPTH || KIND == COPY_STENCIL_BIT
// 읽을 텍셀. (원본 밖이면 가장자리)
ivec2 findTexel() {
	return ivec2(clamp(floor(coordinate), vec2(0.0), vec2(textureSize(sourceImage, 0)) - 1.0));
}
#elif KIND == RESOLVE_DEPTH || KIND == RESOLVE_STENCIL_BIT
ivec2 findTexel() {
	return ivec2(max(floor(coordinate), vec2(0.0)));
}
#endif

void main() {
#if KIND == COPY_FLOAT
	color = textureLod(sourceImage, coordinate / vec2(textureSize(sourceImage, 0)), 0.0);
#elif KIND == COPY_VOLUME
	color = textureLod(sourceImage, vec3(coordinate / vec2(textureSize(sourceImage, 0).xy), depthValue), 0.0);
#elif KIND == COPY_INTEGER
	color = texelFetch(sourceImage, findTexel(), 0);
#elif KIND == COPY_DEPTH || KIND == RESOLVE_DEPTH
	gl_FragDepth = texelFetch(sourceImage, findTexel(), 0).r;
#elif KIND == COPY_STENCIL_BIT || KIND == RESOLVE_STENCIL_BIT
	if ((texelFetch(sourceImage, findTexel(), 0).r & choice) == 0u) {
		discard;
	}
#elif KIND == CLEAR_FLOAT
	color = clearColor;
#elif KIND == CLEAR_INTEGER
	color = uvec4(clearColor);
#endif
}
