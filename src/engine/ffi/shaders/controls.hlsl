// Draws the interface's triangles. scripts/build_shaders.py compiles this into the two .cso files.
cbuffer Screen : register(b0) {
    float2 points; // Window size in points.
    float2 unused;
};
Texture2D picture : register(t0);
SamplerState filtering : register(s0);

struct Corner {
    float4 place : SV_Position;
    float2 uv : TEXCOORD0;
    float4 color : COLOR0;
};

Corner corners(float2 place : POSITION, float2 uv : TEXCOORD0, float4 color : COLOR0) {
    Corner corner;
    corner.place = float4(2.0 * place.x / points.x - 1.0, 1.0 - 2.0 * place.y / points.y, 0.0, 1.0);
    corner.uv = uv;
    corner.color = color;
    return corner;
}

// Interleaved gradient noise: less than half a color step, so flat colors stay flat.
float3 dithered(float3 color, float2 pixel) {
    float noise = frac(52.9829189 * frac(0.06711056 * pixel.x + 0.00583715 * pixel.y));
    return color + (noise - 0.5) * 0.95 / 255.0;
}

float4 pixels(Corner corner) : SV_Target {
    // Colors are multiplied as stored, premultiplied and gamma-encoded, as egui expects.
    float4 color = corner.color * picture.Sample(filtering, corner.uv);
    return float4(dithered(color.rgb, corner.place.xy), color.a);
}
