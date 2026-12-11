// Papel de parede "Aurora" do Vitral: ondas lentas de cor, contínuas entre monitores.
// Barato de propósito: algumas senoides por pixel, desenhado a 30 quadros por segundo e em
// meia resolução (a imagem é suave, a ampliação não aparece).

cbuffer Params : register(b0)
{
    float2 res;      // tamanho do buffer em pixels
    float2 origin;   // canto do monitor na área de trabalho virtual (em unidades de altura)
    float2 span;     // tamanho do monitor em unidades de altura
    float time;
    float pad;
    float4 c1;
    float4 c2;
    float4 c3;
};

struct V
{
    float4 pos : SV_POSITION;
    float2 uv : TEXCOORD0;
};

V VSFull(uint id : SV_VertexID)
{
    V o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.pos = float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
    o.uv = uv;
    return o;
}

float4 PSAurora(V i) : SV_Target
{
    float2 p = origin + i.uv * span;
    float t = time * 0.06;
    float a = sin(p.x * 1.6 + t * 3.1 + sin(p.y * 2.2 - t * 2.0)) * 0.5 + 0.5;
    float b = sin(p.y * 1.9 - t * 2.6 + sin(p.x * 1.3 + t * 1.7) * 1.3) * 0.5 + 0.5;
    float c = sin((p.x + p.y) * 1.1 + t * 2.2) * 0.5 + 0.5;
    float3 col = lerp(c1.rgb, c2.rgb, smoothstep(0.1, 0.9, a));
    col = lerp(col, c3.rgb, b * c * 0.85);
    // Brilho suave no alto, como luz atrás do vidro.
    col += 0.06 * smoothstep(0.6, 0.0, i.uv.y) * c3.rgb;
    // Um pouco de ruído evita faixas no degradê.
    float n = frac(sin(dot(i.pos.xy, float2(12.9898, 78.233))) * 43758.5453);
    return float4(col + (n - 0.5) / 255.0, 1);
}
