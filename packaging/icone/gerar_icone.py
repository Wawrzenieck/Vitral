"""Gera o ícone do Vitral (desenho original): um quadrado arredondado de vidro
dividido em painéis coloridos por filetes escuros, como um vitral, com brilho no topo.
Uso: python gerar_icone.py  -> vitral.ico e PNGs do pacote MSIX."""
from PIL import Image, ImageDraw, ImageFilter
import os

HERE = os.path.dirname(os.path.abspath(__file__))
S = 1024  # desenha grande e reduz

def lerp(a, b, t):
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(len(a)))

def master():
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    pad, r = 64, 210
    box = (pad, pad, S - pad, S - pad)
    mask = Image.new("L", (S, S), 0)
    ImageDraw.Draw(mask).rounded_rectangle(box, r, fill=255)

    # Painéis (polígonos) com cores próprias do Vitral.
    panes = Image.new("RGBA", (S, S))
    d = ImageDraw.Draw(panes)
    cx, cy = S * 0.46, S * 0.54
    pts = [(0, 0), (S * 0.58, 0), (S, 0), (S, S * 0.38), (S, S), (S * 0.30, S), (0, S), (0, S * 0.62)]
    colors = [(64, 140, 255), (120, 92, 255), (236, 92, 168), (255, 150, 84), (255, 206, 92), (72, 210, 170), (40, 190, 232), (84, 118, 240)]
    for i in range(len(pts)):
        a, b = pts[i], pts[(i + 1) % len(pts)]
        d.polygon([(cx, cy), a, b], fill=colors[i] + (255,))
    # Leve gradiente de luz de cima para baixo.
    shade = Image.new("RGBA", (S, S))
    sd = ImageDraw.Draw(shade)
    for y in range(S):
        t = y / S
        sd.line([(0, y), (S, y)], fill=(255, 255, 255, int(70 * (1 - t))) if t < 0.5 else (0, 0, 40, int(90 * (t - 0.5))))
    panes = Image.alpha_composite(panes, shade)

    # Filetes de chumbo entre os painéis e um anel central.
    lead = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ld = ImageDraw.Draw(lead)
    w = 26
    for p in pts:
        ld.line([(cx, cy), p], fill=(18, 20, 34, 255), width=w)
    ld.ellipse((cx - 120, cy - 120, cx + 120, cy + 120), outline=(18, 20, 34, 255), width=w)
    ld.ellipse((cx - 94, cy - 94, cx + 94, cy + 94), fill=(250, 252, 255, 235))
    panes = Image.alpha_composite(panes, lead)

    body = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    body.paste(panes, (0, 0), mask)

    # Moldura escura e reflexo de vidro no topo.
    frame = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    fd = ImageDraw.Draw(frame)
    fd.rounded_rectangle(box, r, outline=(18, 20, 34, 255), width=34)
    gloss = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    gd = ImageDraw.Draw(gloss)
    gd.ellipse((pad - 140, pad - 520, S - pad + 140, S * 0.42), fill=(255, 255, 255, 62))
    gm = Image.new("L", (S, S), 0)
    ImageDraw.Draw(gm).rounded_rectangle((box[0] + 20, box[1] + 20, box[2] - 20, box[3] - 20), r - 20, fill=255)
    g2 = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    g2.paste(gloss, (0, 0), gm)

    shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    ImageDraw.Draw(shadow).rounded_rectangle((pad, pad + 22, S - pad, S - pad + 22), r, fill=(0, 0, 0, 110))
    shadow = shadow.filter(ImageFilter.GaussianBlur(22))

    out = Image.alpha_composite(img, shadow)
    out = Image.alpha_composite(out, body)
    out = Image.alpha_composite(out, g2)
    out = Image.alpha_composite(out, frame)
    return out

def main():
    m = master()
    m.resize((512, 512), Image.LANCZOS).save(os.path.join(HERE, "vitral-512.png"))
    sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
    m.resize((256, 256), Image.LANCZOS).save(os.path.join(HERE, "vitral.ico"), sizes=[(s, s) for s in sizes])
    assets = os.path.join(HERE, "..", "msix", "Assets")
    os.makedirs(assets, exist_ok=True)
    for name, size in [("Square44x44Logo.png", 44), ("Square150x150Logo.png", 150), ("StoreLogo.png", 50),
                       ("Square44x44Logo.targetsize-24_altform-unplated.png", 24),
                       ("Square44x44Logo.targetsize-256_altform-unplated.png", 256)]:
        m.resize((size, size), Image.LANCZOS).save(os.path.join(assets, name))
    wide = Image.new("RGBA", (310, 150), (0, 0, 0, 0))
    wide.alpha_composite(m.resize((130, 130), Image.LANCZOS), (90, 10))
    wide.save(os.path.join(assets, "Wide310x150Logo.png"))

if __name__ == "__main__":
    main()
