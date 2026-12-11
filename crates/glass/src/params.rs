/// Níveis de qualidade do vidro.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Quality {
    /// Redução 1/4, 2 passos de desfoque, no máximo 20 atualizações/s por causa da tela de trás.
    Baixo,
    /// Redução 1/2, 3 passos, até 30/s.
    Medio,
    /// Redução 1/2, 4 passos, na taxa do monitor.
    #[default]
    Alto,
    /// Vidro estático: sem captura nenhuma.
    Economia,
}

impl Quality {
    pub fn label(self) -> &'static str {
        match self {
            Quality::Baixo => "Baixo",
            Quality::Medio => "Médio",
            Quality::Alto => "Alto",
            Quality::Economia => "Economia",
        }
    }

    /// Lê o nome salvo nas configurações (aceita com ou sem acento).
    pub fn from_label(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "baixo" => Some(Quality::Baixo),
            "médio" | "medio" => Some(Quality::Medio),
            "alto" => Some(Quality::Alto),
            "economia" => Some(Quality::Economia),
            _ => None,
        }
    }

    pub fn uses_capture(self) -> bool {
        self != Quality::Economia
    }

    /// Fator de redução antes do desfoque.
    pub fn downsample(self) -> u32 {
        match self {
            Quality::Baixo => 4,
            _ => 2,
        }
    }

    /// Passos do Kawase duplo (cada passo dobra o raio do desfoque).
    pub fn blur_passes(self) -> u32 {
        match self {
            Quality::Baixo => 2,
            Quality::Medio => 3,
            Quality::Alto | Quality::Economia => 4,
        }
    }

    /// Intervalo mínimo entre atualizações causadas por mudança na tela de trás.
    /// Animações do próprio vidro sempre rodam na taxa do monitor.
    pub fn min_capture_interval_ms(self) -> u64 {
        match self {
            Quality::Baixo => 50,
            Quality::Medio => 33,
            Quality::Alto => 0,
            Quality::Economia => u64::MAX,
        }
    }
}

/// Uma fonte de luz do vidro.
#[derive(Clone, Copy, Debug)]
pub struct Light {
    /// De onde a luz vem, em graus (0 = direita, 90 = baixo, 225 = canto superior esquerdo).
    pub angle_deg: f32,
    pub intensity: f32,
    /// Quanto maior, mais concentrado o brilho.
    pub sharpness: f32,
    pub color: [f32; 3],
}

impl Light {
    pub fn dir(&self) -> [f32; 2] {
        let a = self.angle_deg.to_radians();
        [a.cos(), a.sin()]
    }
}

/// Aparência do vidro (o que o usuário poderá ajustar nas configurações).
#[derive(Clone, Copy, Debug)]
pub struct GlassParams {
    pub corner_radius: f32,
    pub refraction: f32,
    pub edge_width: f32,
    pub chroma: f32,
    pub tint: [f32; 4],
    /// Cor base quando a captura está desligada.
    pub static_tint: [f32; 3],
    pub light1: Light,
    pub light2: Light,
    pub cursor_radius: f32,
    pub cursor_intensity: f32,
    pub grain: f32,
    pub shadow_opacity: f32,
    pub shadow_radius: f32,
    pub shadow_offset_y: f32,
    pub rim_intensity: f32,
    /// Opacidade do corpo no vidro estático.
    pub body_alpha: f32,
    pub saturation: f32,
}

impl Default for GlassParams {
    fn default() -> Self {
        Self {
            corner_radius: 26.0,
            refraction: 22.0,
            edge_width: 18.0,
            chroma: 0.18,
            tint: [1.0, 1.0, 1.0, 0.10],
            static_tint: [0.16, 0.17, 0.20],
            light1: Light { angle_deg: 235.0, intensity: 0.55, sharpness: 2.5, color: [1.0, 1.0, 1.0] },
            light2: Light { angle_deg: 55.0, intensity: 0.22, sharpness: 3.0, color: [0.85, 0.92, 1.0] },
            cursor_radius: 90.0,
            cursor_intensity: 0.10,
            grain: 0.018,
            shadow_opacity: 0.28,
            shadow_radius: 22.0,
            shadow_offset_y: 8.0,
            rim_intensity: 0.40,
            body_alpha: 0.72,
            saturation: 1.35,
        }
    }
}

impl GlassParams {
    /// Predefinições de luz para testar (o atalho L alterna entre elas).
    pub fn light_presets() -> [(Light, Light); 3] {
        [
            (
                Light { angle_deg: 235.0, intensity: 0.55, sharpness: 2.5, color: [1.0, 1.0, 1.0] },
                Light { angle_deg: 55.0, intensity: 0.22, sharpness: 3.0, color: [0.85, 0.92, 1.0] },
            ),
            (
                Light { angle_deg: 270.0, intensity: 0.75, sharpness: 4.0, color: [1.0, 0.97, 0.9] },
                Light { angle_deg: 90.0, intensity: 0.10, sharpness: 2.0, color: [1.0, 1.0, 1.0] },
            ),
            (
                Light { angle_deg: 180.0, intensity: 0.6, sharpness: 2.0, color: [1.0, 0.75, 0.85] },
                Light { angle_deg: 0.0, intensity: 0.6, sharpness: 2.0, color: [0.7, 0.85, 1.0] },
            ),
        ]
    }
}
