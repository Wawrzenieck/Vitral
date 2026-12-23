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

float hash1(float2 p)
{
    p = frac(p * float2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return frac(p.x * p.y);
}

float4 finish(float3 col, float2 pos)
{
    float n = frac(sin(dot(pos, float2(12.9898, 78.233))) * 43758.5453);
    return float4(col + (n - 0.5) / 255.0, 1);
}

// "Ondas": camadas de mar no fim de tarde, a da frente mais escura.
float4 PSWaves(V i) : SV_Target
{
    float2 p = origin + i.uv * span;
    float y = i.uv.y;
    float t = time * 0.22;
    float3 col = lerp(float3(0.96, 0.52, 0.36), float3(0.24, 0.16, 0.42), smoothstep(0.55, 0.0, y));
    // Sol baixo, com o clarão em volta.
    float2 d = (i.uv - float2(0.5, 0.40)) * span;
    float r = length(d);
    col += float3(1.0, 0.62, 0.34) * (0.85 * smoothstep(0.105, 0.098, r) + 0.20 * exp(-r * 4.5));
    [unroll] for (int k = 0; k < 6; k++)
    {
        float f = k / 5.0;
        float h = 0.47 + 0.095 * k
            + (0.012 + 0.012 * f) * sin(p.x * (5.5 - 2.4 * f) + t * (1.0 + 0.9 * f) + k * 2.1)
            + (0.006 + 0.008 * f) * sin(p.x * (11.0 - 4.0 * f) - t * (1.3 + 0.5 * f) + k * 4.7);
        float edge = 1.5 / res.y;
        float in_wave = smoothstep(h - edge, h + edge, y);
        float3 wave = lerp(float3(0.62, 0.33, 0.44), float3(0.045, 0.055, 0.16), f);
        // Fio de luz na crista.
        wave += float3(0.95, 0.55, 0.40) * 0.32 * (1.0 - f) * exp(-(y - h) * 60.0);
        col = lerp(col, wave, in_wave);
    }
    return finish(col, i.pos.xy);
}

float stars(float2 p, float cell, float size, float bright)
{
    float2 q = p * cell;
    float2 id = floor(q);
    float h = hash1(id);
    if (h < 0.72) return 0;
    float2 c = float2(hash1(id + 17.0), hash1(id + 31.0)) * 0.7 + 0.15;
    float d = length(frac(q) - c) / cell;
    float blink = 0.72 + 0.28 * sin(time * (0.5 + h * 1.6) + h * 90.0);
    return bright * blink * (h - 0.6) * 2.5 * smoothstep(size, 0.0, d);
}

// "Noite estrelada": céu que gira bem devagar, faixa da galáxia, montanhas e uma estrela cadente.
float4 PSStars(V i) : SV_Target
{
    float2 p = origin + i.uv * span;
    float y = i.uv.y;
    float3 col = lerp(float3(0.012, 0.018, 0.055), float3(0.085, 0.13, 0.27), pow(saturate(y), 1.6));
    float a = time * 0.0035;
    float2 s = float2(p.x * cos(a) - p.y * sin(a), p.x * sin(a) + p.y * cos(a));
    float band = s.y - s.x * 0.45 + 0.10 * sin(s.x * 2.3);
    float haze = exp(-band * band * 9.0) * (0.65 + 0.35 * sin(s.x * 5.0 + 1.7 * sin(s.y * 6.0)));
    col += haze * float3(0.10, 0.085, 0.17);
    float px = span.y / res.y;
    float sky = stars(s, 26.0, 1.5 * px, 0.8) + stars(s + 7.3, 13.0, 2.0 * px, 1.0) + stars(s + 3.1, 5.0, 2.8 * px, 1.2);
    col += sky * float3(0.88, 0.93, 1.0);
    // Estrela cadente: uma a cada 11 segundos, num lugar diferente.
    float turn = floor(time / 11.0), f = frac(time / 11.0) * 11.0;
    if (f < 0.9)
    {
        float2 from = float2(0.15 + 0.6 * hash1(float2(turn, 3.0)), 0.06 + 0.22 * hash1(float2(turn, 9.0))) * span;
        float2 dir = normalize(float2(0.86, 0.38));
        float2 v = i.uv * span - (from + dir * f * 0.55);
        float along = dot(v, -dir), side = abs(dot(v, float2(-dir.y, dir.x)));
        float tail = (along > 0.0 ? smoothstep(0.24, 0.0, along) : 0.0) * smoothstep(1.6 * px, 0.0, side);
        col += tail * smoothstep(0.9, 0.5, f) * float3(0.9, 0.95, 1.0);
    }
    [unroll] for (int k = 0; k < 2; k++)
    {
        float x = p.x * (1.9 + k * 0.8) + k * 5.0;
        float h = 0.80 + 0.085 * k - 0.055 * sin(x) - 0.030 * sin(x * 2.3 + 1.0) - 0.012 * sin(x * 5.7) - 0.006 * sin(x * 13.0);
        float3 hill = k == 0 ? float3(0.040, 0.062, 0.135) : float3(0.016, 0.024, 0.060);
        col = lerp(col, hill, smoothstep(h - 1.5 / res.y, h + 1.5 / res.y, y));
    }
    return finish(col, i.pos.xy);
}

// "Luzes": bolas de luz desfocadas subindo devagar.
float4 PSLights(V i) : SV_Target
{
    float2 p = i.uv * span;
    float3 col = lerp(float3(0.120, 0.060, 0.190), float3(0.040, 0.095, 0.200), i.uv.x);
    col += 0.22 * exp(-2.2 * length(p - span * float2(0.25, 1.0))) * float3(1.0, 0.45, 0.55);
    [unroll] for (int k = 0; k < 18; k++)
    {
        float h = hash1(float2(k + 1.0, 5.0)), g = hash1(float2(k + 3.0, 11.0));
        float r = 0.050 + 0.17 * h * h;
        float2 c;
        c.x = (frac(h * 7.13 + g) * 1.1 - 0.05) * span.x + 0.05 * sin(time * (0.10 + 0.1 * g) + k);
        c.y = (1.25 - frac(g * 3.7 + time * (0.006 + 0.010 * h)) * 1.5) * span.y;
        float d = length(p - c);
        float disc = smoothstep(r, r * 0.90, d) * (0.55 + 0.45 * smoothstep(r * 0.55, r, d));
        float3 tone = g < 0.34 ? float3(1.0, 0.55, 0.32) : g < 0.67 ? float3(0.36, 0.62, 1.0) : float3(0.86, 0.42, 0.95);
        col += tone * disc * (0.20 + 0.24 * frac(h * 13.0)) * (0.8 + 0.2 * sin(time * 0.4 + k * 1.7));
    }
    return finish(col, i.pos.xy);
}

// "Seda": dobras de tecido com brilho.
float4 PSSilk(V i) : SV_Target
{
    float2 p = (origin + i.uv * span) * 1.9;
    float t = time * 0.07;
    float2 q = p;
    [unroll] for (int k = 1; k < 5; k++)
    {
        q.x += 0.42 / k * sin(k * 1.7 * q.y + t * 1.9 + k * 1.3);
        q.y += 0.36 / k * cos(k * 1.4 * q.x - t * 1.5 + k * 0.7);
    }
    float f = sin(q.x * 2.1 + q.y * 1.7);
    float fold = sin(q.x * 5.2 - q.y * 4.1);
    float shine = pow(saturate(f * 0.5 + 0.5), 5.0) * 0.55 + 0.30 * pow(saturate(fold * 0.5 + 0.5), 7.0);
    float3 col = lerp(float3(0.030, 0.055, 0.150), float3(0.085, 0.300, 0.480), f * 0.5 + 0.5);
    col = lerp(col, float3(0.330, 0.180, 0.560), 0.55 * (sin(q.y * 1.6 - t) * 0.5 + 0.5));
    col += shine * float3(0.26, 0.38, 0.48);
    return finish(col, i.pos.xy);
}
