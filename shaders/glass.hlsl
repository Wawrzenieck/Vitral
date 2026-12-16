// Vitral — shaders do Vidro Líquido.
// Compilados no build (fxc, shader model 5.0) e embutidos no executável.
//
// Passos:
//   PSExtract   : lê a região da tela capturada (com rotação do monitor) já reduzida.
//   PSDown/PSUp : desfoque Kawase duplo (equivalente visual ao gaussiano, bem mais barato).
//   PSComposite : forma arredondada (SDF), refração na borda, aberração cromática,
//                 duas luzes especulares, reflexo do cursor, tinta, granulado e sombra.

Texture2D    Src  : register(t0);
SamplerState Lin  : register(s0);

struct VSOut {
    float4 pos : SV_Position;
    float2 uv  : TEXCOORD0;
};

// Triângulo que cobre a tela inteira, sem buffer de vértices.
VSOut VSMain(uint id : SV_VertexID) {
    VSOut o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.uv = uv;
    o.pos = float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
    return o;
}

// ---------------------------------------------------------------- passes de desfoque
cbuffer PassParams : register(b0) {
    float2 srcTexel;   // 1 / tamanho da textura de origem
    float2 dstTexel;   // 1 / tamanho do destino
    float2 uvOrigin;   // extract: uv de origem correspondente a (0,0) do destino
    float2 uvAxisX;    // extract: deslocamento de uv de origem quando x do destino vai de 0 a 1
    float2 uvAxisY;    // extract: idem para y
    float  kawase;     // multiplicador de distância do Kawase
    float  _pad0;
};

float2 MapExtract(float2 uv) {
    return uvOrigin + uv.x * uvAxisX + uv.y * uvAxisY;
}

float4 PSExtract(VSOut i) : SV_Target {
    float2 d = dstTexel * 0.25;
    float4 c = Src.Sample(Lin, MapExtract(i.uv + float2(-d.x, -d.y)));
    c += Src.Sample(Lin, MapExtract(i.uv + float2( d.x, -d.y)));
    c += Src.Sample(Lin, MapExtract(i.uv + float2(-d.x,  d.y)));
    c += Src.Sample(Lin, MapExtract(i.uv + float2( d.x,  d.y)));
    c *= 0.25;
    c.a = 1;
    return c;
}

float4 PSDown(VSOut i) : SV_Target {
    float2 hp = srcTexel * 0.5 * kawase;
    float4 s = Src.Sample(Lin, i.uv) * 4.0;
    s += Src.Sample(Lin, i.uv - hp);
    s += Src.Sample(Lin, i.uv + hp);
    s += Src.Sample(Lin, i.uv + float2(hp.x, -hp.y));
    s += Src.Sample(Lin, i.uv - float2(hp.x, -hp.y));
    return s / 8.0;
}

float4 PSUp(VSOut i) : SV_Target {
    float2 hp = srcTexel * 0.5 * kawase;
    float4 s = Src.Sample(Lin, i.uv + float2(-hp.x * 2.0, 0.0));
    s += Src.Sample(Lin, i.uv + float2(-hp.x, hp.y)) * 2.0;
    s += Src.Sample(Lin, i.uv + float2(0.0, hp.y * 2.0));
    s += Src.Sample(Lin, i.uv + float2(hp.x, hp.y)) * 2.0;
    s += Src.Sample(Lin, i.uv + float2(hp.x * 2.0, 0.0));
    s += Src.Sample(Lin, i.uv + float2(hp.x, -hp.y)) * 2.0;
    s += Src.Sample(Lin, i.uv + float2(0.0, -hp.y * 2.0));
    s += Src.Sample(Lin, i.uv + float2(-hp.x, -hp.y)) * 2.0;
    return s / 12.0;
}

// ---------------------------------------------------------------- composição final
cbuffer GlassParams : register(b0) {
    float2 viewSize;      // tamanho da janela em px
    float2 regionOrigin;  // px da janela que corresponde ao uv (0,0) da textura desfocada
    float2 regionSize;    // px cobertos pela textura desfocada
    float2 cursorPx;      // cursor em px da janela (negativo = fora)
    float4 shape;         // x, y, largura, altura em px
    float  radius;        // raio dos cantos em px
    float  refraction;    // força da refração (px na borda)
    float  edgeWidth;     // largura da faixa de refração em px
    float  chroma;        // aberração cromática (0..1)
    float4 tint;          // rgb + força
    float4 light1;        // xy direção de onde a luz vem, z intensidade, w nitidez
    float4 light1Color;
    float4 light2;
    float4 light2Color;
    float  cursorRadius;
    float  cursorIntensity;
    float  grain;
    float  mode;          // 0 = vidro vivo (com captura), 1 = vidro estático
    float  shadowOpacity;
    float  shadowRadius;
    float  shadowOffsetY;
    float  rimIntensity;
    float  bodyAlpha;     // opacidade do corpo no vidro estático
    float  saturation;
    float  scale;         // escala de DPI
    float  _pad1;
};

float SdRoundBox(float2 p, float2 b, float r) {
    float2 q = abs(p) - b + r;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

float ShapeSd(float2 px) {
    float2 c = shape.xy + shape.zw * 0.5;
    float r = min(radius, min(shape.z, shape.w) * 0.5);
    return SdRoundBox(px - c, shape.zw * 0.5, r);
}

float Hash(float2 p) {
    p = frac(p * float2(443.897, 441.423));
    p += dot(p, p.yx + 19.19);
    return frac((p.x + p.y) * p.x);
}

float3 SampleBg(float2 px) {
    float2 uv = (px - regionOrigin) / regionSize;
    return Src.SampleLevel(Lin, uv, 0).rgb;
}

float4 PSComposite(VSOut i) : SV_Target {
    float2 px = i.uv * viewSize;
    float d = ShapeSd(px);

    // Sombra suave sob a forma.
    float sd = ShapeSd(px - float2(0.0, shadowOffsetY));
    float shadowA = shadowOpacity * (1.0 - smoothstep(-shadowRadius * 0.4, shadowRadius, sd));

    float coverage = saturate(0.5 - d);
    if (coverage <= 0.0) {
        return float4(0, 0, 0, shadowA);
    }

    // Normal da borda a partir do gradiente do campo de distância.
    float2 e = float2(1.0, 0.0);
    float2 n = float2(ShapeSd(px + e.xy) - ShapeSd(px - e.xy), ShapeSd(px + e.yx) - ShapeSd(px - e.yx));
    float nl = length(n);
    n = nl > 1e-4 ? n / nl : float2(0, 0);

    // O bisel termina antes de encontrar a outra borda, inclusive em formas bem finas.
    float bevel = max(min(edgeWidth, min(shape.z, shape.w) * 0.5), 1.0);
    float depth = saturate(-d / bevel);
    float edge = 1.0 - depth;
    // Lente arredondada: a curva sobe suave (sem "degrau" onde a refração começa).
    float edgeMask = edge * edge * (3.0 - 2.0 * edge) * edge;
    float bend = refraction * edgeMask;

    float3 col;
    if (mode < 0.5) {
        float2 off = -n * bend;
        // A cor separa no contorno; o desvio fica neutro ao entrar no vidro.
        float fringe = chroma * edge * edge;
        float r = SampleBg(px + off * (1.0 + fringe)).r;
        float g = SampleBg(px + off).g;
        float b = SampleBg(px + off * (1.0 - fringe)).b;
        col = float3(r, g, b);
        float l = dot(col, float3(0.299, 0.587, 0.114));
        col = lerp(l.xxx, col, saturation);
        col = lerp(col, tint.rgb, tint.a);
    } else {
        // Vidro estático: sem captura; um gradiente sutil dá volume.
        float t = saturate((px.y - shape.y) / max(shape.w, 1.0));
        col = tint.rgb * lerp(1.12, 0.92, t);
    }

    // Duas luzes: brilho especular concentrado na borda voltada para cada luz.
    float lightFacing1 = saturate(dot(n, normalize(light1.xy)));
    float lightFacing2 = saturate(dot(n, normalize(light2.xy)));
    float s1 = pow(lightFacing1, light1.w) * light1.z;
    float s2 = pow(lightFacing2, light2.w) * light2.z;
    col += (light1Color.rgb * s1 + light2Color.rgb * s2) * edgeMask;

    // Volume: brilho macio no terço de cima e leve sombra na borda de baixo (vidro grosso).
    float ty = saturate((px.y - shape.y) / max(shape.w, 1.0));
    col += (1.0 - smoothstep(0.0, 0.42, ty)) * 0.035 * (1.0 - edgeMask);
    col *= 1.0 - 0.10 * edgeMask * saturate(n.y);

    // Filete de luz fino na borda.
    float rimLine = exp(-pow((d + 0.9 * scale) / (0.8 * scale), 2.0));
    float rimLight = 0.35 + 0.65 * max(lightFacing1, lightFacing2);
    col += rimLine * rimIntensity * rimLight;
    // Contorno escuro bem fino por fora do filete: a forma se destaca até sobre fundos claros.
    float outline = exp(-pow((d + 0.25 * scale) / (0.45 * scale), 2.0));
    col *= 1.0 - outline * 0.10;

    // Reflexo que acompanha o cursor.
    if (cursorPx.x > -9000.0) {
        float2 dc = px - cursorPx;
        float k = exp(-dot(dc, dc) / max(cursorRadius * cursorRadius, 1.0));
        col += k * cursorIntensity * (0.45 + 0.55 * edge);
    }

    // Granulado sutil (fixo, não anima, para não gastar quadros).
    col += (Hash(floor(px)) - 0.5) * grain;

    float a = coverage * (mode < 0.5 ? 1.0 : bodyAlpha);
    float4 glass = float4(saturate(col) * a, a);
    return glass + float4(0, 0, 0, shadowA) * (1.0 - glass.a);
}
