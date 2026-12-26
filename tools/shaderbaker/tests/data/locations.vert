#version 300 es
struct Light {
	vec3 position;
	float range;
	bool isOn;
};
uniform Light lights[3];
uniform mat3 normalMatrix;
uniform float weights[4];
uniform vec2 unusedPair;
uniform bool isFlipped;
uniform sampler2D heightList[2];
layout(std140) uniform JointBlock {
	mat4 jointMatrices[4];
};
const bool IS_USED = false;
/* in vec4 commentedAttribute; out vec4 commentedVarying; */
#ifdef NEVER_DEFINED
in vec4 skippedAttribute;
out vec4 skippedVarying;
#endif
#define DECLARE_VARYING(type, name) out type name;
DECLARE_VARYING(mat3, frame)
layout(location = 5) in vec3 vertexPosition;
in mat4 instanceMatrix;
in vec4 unusedAttribute;
in uvec4 joints;
out vec2 uvList[2];
flat out int number;
out vec3 notRead;
out float neverWritten;
void main() {
	int id = gl_VertexID + gl_InstanceID;
	if (IS_USED) {
		id += int(unusedPair.x);
	}
	notRead = vertexPosition;
	number = id;
	uvList[0] = vertexPosition.xy;
	uvList[1] = vec2(weights[id]) + texelFetch(heightList[1], ivec2(0), 0).xy;
	frame = normalMatrix;
	gl_Position = instanceMatrix * jointMatrices[joints.x] * vec4(vertexPosition + lights[id].position * lights[1].range, isFlipped ? 1.0 : 2.0);
}
