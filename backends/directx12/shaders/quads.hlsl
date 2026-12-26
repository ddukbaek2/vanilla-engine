//==============================================================================
// 장치가 스스로 그리는 네모의 셰이더. (옮기기, 풀기, 밉맵, 패스 가운데의 비우기)
// - 실행 중에 짓지 않는다. build.sh 가 함수마다 DXIL 하나를 짓고, 크레이트가 그 바이트를 품는다. 이 글을 고치면 build.sh 를 다시 돌린다.
// - 자리는 판의 행으로 센다. 첫 행이 GL 의 아래라, 네모의 자리를 뒤집지 않고 그대로 쓴다.
// - 읽는 것은 모두 t0 이다. 색과 깊이와 스텐실은 장 하나를 배열로 본 것이고, 멀티샘플은 첫 표본만 읽는다. 스텐실의 값은 둘째 성분에 있다.
//==============================================================================
cbuffer QuadValues : register(b0) {
	// 대상의 네모. (왼쪽, 아래, 오른쪽, 위)
	float4 targetRect;
	// 원본의 네모. (텍셀)
	float4 sourceRect;
	float2 targetSize;
	// 비우는 깊이, 3D 의 밉맵이면 읽을 깊이의 자리. (0 ~ 1)
	float depthValue;
	// 색을 옮길 때는 선형이면 1, 스텐실을 옮길 때는 볼 비트.
	uint choice;
	float4 clearColor;
};
SamplerState nearestSampler : register(s0);
SamplerState linearSampler : register(s1);
Texture2DArray<float4> colorImage : register(t0);
Texture3D<float4> volumeImage : register(t0);
Texture2DArray<uint4> integerImage : register(t0);
Texture2DArray<float> depthImage : register(t0);
Texture2DMS<float> multisampleDepthImage : register(t0);
Texture2DArray<uint4> stencilImage : register(t0);
Texture2DMS<uint4> multisampleStencilImage : register(t0);

struct QuadVertex {
	float4 position : SV_Position;
	float2 coordinate : TEXCOORD0;
};

QuadVertex quadVertex(uint index : SV_VertexID) {
	float2 corner = float2(float(index & 1), float(index >> 1));
	float2 pixel = lerp(targetRect.xy, targetRect.zw, corner);
	QuadVertex output;
	output.position = float4(pixel.x / targetSize.x * 2.0 - 1.0, 1.0 - pixel.y / targetSize.y * 2.0, depthValue, 1.0);
	output.coordinate = lerp(sourceRect.xy, sourceRect.zw, corner);
	return output;
}

float4 copyFloat(QuadVertex input) : SV_Target {
	float3 size;
	colorImage.GetDimensions(size.x, size.y, size.z);
	float3 place = float3(input.coordinate / size.xy, 0.0);
	return choice != 0 ? colorImage.SampleLevel(linearSampler, place, 0.0) : colorImage.SampleLevel(nearestSampler, place, 0.0);
}

float4 copyVolume(QuadVertex input) : SV_Target {
	float3 size;
	volumeImage.GetDimensions(size.x, size.y, size.z);
	return volumeImage.SampleLevel(linearSampler, float3(input.coordinate / size.xy, depthValue), 0.0);
}

uint4 copyInteger(QuadVertex input) : SV_Target {
	float3 size;
	integerImage.GetDimensions(size.x, size.y, size.z);
	return integerImage.Load(int4(clamp(floor(input.coordinate), 0.0, size.xy - 1.0), 0, 0));
}

float copyDepth(QuadVertex input) : SV_Depth {
	float3 size;
	depthImage.GetDimensions(size.x, size.y, size.z);
	return depthImage.Load(int4(clamp(floor(input.coordinate), 0.0, size.xy - 1.0), 0, 0));
}

float resolveDepth(QuadVertex input) : SV_Depth {
	return multisampleDepthImage.Load(int2(max(floor(input.coordinate), 0.0)), 0);
}

void copyStencilBit(QuadVertex input) {
	float3 size;
	stencilImage.GetDimensions(size.x, size.y, size.z);
	if ((stencilImage.Load(int4(clamp(floor(input.coordinate), 0.0, size.xy - 1.0), 0, 0)).g & choice) == 0) {
		discard;
	}
}

void resolveStencilBit(QuadVertex input) {
	if ((multisampleStencilImage.Load(int2(max(floor(input.coordinate), 0.0)), 0).g & choice) == 0) {
		discard;
	}
}

float4 clearFloat(QuadVertex input) : SV_Target {
	return clearColor;
}

uint4 clearInteger(QuadVertex input) : SV_Target {
	return uint4(clearColor);
}
