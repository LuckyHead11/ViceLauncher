//! Curated launch-option metadata and hardware-aware presets for the port options menu.
//! Researched from the shipped recipes and PortWatch's top ports (Whiskey, SHADDER, VODKA,
//! larp-more-better, PengVIn, Darner, Larpcity/CNF, VIctory lowmem, AMER, LMB, MiniXS).

use crate::score::Rig;
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::BTreeMap;
use vl_core::recipe::{FlagSpec, Recipe};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuChoice {
    pub value: Cow<'static, str>,
    pub label: Cow<'static, str>,
    pub hint: &'static str,
    /// Shown as a recommended pick for this card class (GPU vendor / VRAM).
    pub tag: &'static str,
}

const fn c(
    value: &'static str,
    label: &'static str,
    hint: &'static str,
    tag: &'static str,
) -> MenuChoice {
    MenuChoice {
        value: Cow::Borrowed(value),
        label: Cow::Borrowed(label),
        hint,
        tag,
    }
}

const CONSOLE_MODEL: &[MenuChoice] = &[
    c(
        "series-x",
        "Series X",
        "Full 10 GB console profile, best on 16 GB+ cards",
        "16 GB+",
    ),
    c(
        "series-s",
        "Series S",
        "Lighter 8 GB profile, safer on 8–12 GB cards",
        "8–12 GB",
    ),
];

const UNIMPLEMENTED: &[MenuChoice] = &[
    c(
        "trap",
        "Stop safely",
        "An unsupported call stops instead of silently continuing",
        "",
    ),
    c("zero", "Return zero", "Continue past unsupported calls", ""),
];

const RES_VICTORY: &[MenuChoice] = &[
    c("1440", "1440p", "2560×1440 output and scene", "12 GB+"),
    c(
        "1080to1440",
        "1080p → 1440p",
        "A 1080p scene the game upscales to 1440p, faster",
        "8 GB",
    ),
    c("4k", "4K", "Stock 3840×2160 output", "high-end"),
];

const DLSS_MODES: &[MenuChoice] = &[
    c(
        "quality",
        "Quality",
        "Best image quality, moderate speed-up",
        "12 GB+",
    ),
    c(
        "balanced",
        "Balanced",
        "Balanced sharpness and performance",
        "8 GB",
    ),
    c(
        "performance",
        "Performance",
        "Softer image, faster frames",
        "6–8 GB",
    ),
    c(
        "ultraperformance",
        "Ultra Performance",
        "Fastest DLSS preset, softest image",
        "",
    ),
    c(
        "dlaa",
        "DLAA",
        "Native resolution with DLSS anti-aliasing",
        "",
    ),
    c("off", "Off", "Disable DLSS upscaling", ""),
];

const FRAMEGEN: &[MenuChoice] = &[
    c(
        "2",
        "2×",
        "One generated frame per drawn frame, RTX 40 / RDNA 3",
        "RTX 40/50",
    ),
    c("3", "3×", "Multi-frame generation, RTX 50", "RTX 50"),
    c("4", "4×", "Multi-frame generation, RTX 50", ""),
    c("5", "5×", "Multi-frame generation, RTX 50", ""),
    c("6", "6×", "Multi-frame generation, RTX 50", ""),
];

const FG_TYPE: &[MenuChoice] = &[
    c(
        "auto",
        "Auto",
        "DLSS frame generation when available, otherwise FSR 3",
        "Recommended",
    ),
    c("dlss", "DLSS", "NVIDIA DLSS frame generation", "NVIDIA"),
    c("fsr", "FSR 3", "AMD FidelityFX frame generation", "AMD"),
    c("fsr4", "FSR 4", "Experimental, 2× at most", ""),
];

const FPS_CAP: &[MenuChoice] = &[
    c("30", "30 fps", "Console pace, lowest load", "6 GB"),
    c("60", "60 fps", "Smooth and predictable", "Recommended"),
    c("120", "120 fps", "High refresh displays", "high-end"),
    c(
        "1000",
        "Uncapped",
        "No frame cap, even frame pacing only",
        "",
    ),
];

const PRECOMPILE: &[MenuChoice] = &[
    c(
        "smart",
        "Smart",
        "Compile essential shaders first, then the rest in the background",
        "Recommended",
    ),
    c(
        "first",
        "Previously used",
        "Warm shaders from earlier runs first",
        "",
    ),
    c(
        "all",
        "All",
        "Everything before play, slowest start, fewest hitches",
        "",
    ),
    c("off", "Off", "No precompile pass", ""),
];

const OUTPUT_SIZES: &[MenuChoice] = &[
    c(
        "monitor",
        "Monitor native",
        "Match the screen's own resolution",
        "Recommended",
    ),
    c("1280x720", "720p", "1280×720", "6 GB"),
    c("1920x1080", "1080p", "1920×1080", "6–8 GB"),
    c("2560x1440", "1440p", "2560×1440", "12 GB+"),
    c("3440x1440", "Ultrawide 1440p", "3440×1440 (21:9)", ""),
    c("3840x2160", "4K", "3840×2160", "high-end"),
    c("5120x2160", "Super ultrawide", "5120×2160 (21:9)", ""),
];

const PENGVIN_UPSCALER_QUALITY: &[MenuChoice] = &[
    c("native", "Native", "No upscaling", "16 GB+"),
    c("ultra_quality", "Ultra Quality", "Very close to native", ""),
    c(
        "quality",
        "Quality",
        "Best default for most cards",
        "12 GB+",
    ),
    c("balanced", "Balanced", "Sharpness and speed", "8 GB"),
    c("performance", "Performance", "Faster, softer", "6 GB"),
    c(
        "ultra_performance",
        "Ultra Performance",
        "Fastest, softest",
        "",
    ),
];

const UPSCALER: &[MenuChoice] = &[
    c("dlss", "DLSS", "NVIDIA DLSS, best on RTX cards", "NVIDIA"),
    c(
        "dlss-rr",
        "DLSS Ray Reconstruction",
        "DLSS ray reconstruction",
        "",
    ),
    c(
        "fsr",
        "FSR",
        "AMD FidelityFX Super Resolution, works on most cards",
        "AMD",
    ),
    c("dittosr", "DittoSR", "DittoSR super resolution", ""),
    c("xess", "XeSS", "Intel XeSS, Arc and other GPUs", "Intel"),
    c(
        "native",
        "Native / DLAA",
        "Native resolution with DLSS anti-aliasing",
        "",
    ),
    c("off", "Off", "No upscaling", ""),
];

const FSR_MODES: &[MenuChoice] = &[
    c(
        "auto",
        "Auto",
        "Picks quality when AMD's files are present",
        "Recommended",
    ),
    c("native", "Native", "Native resolution with FSR", ""),
    c("quality", "Quality", "Best image quality", "12 GB+"),
    c("balanced", "Balanced", "Sharpness and speed", "8 GB"),
    c("performance", "Performance", "Faster, softer", "6 GB"),
    c(
        "ultraperformance",
        "Ultra Performance",
        "Fastest, softest",
        "",
    ),
];

const PENGVIN_RT: &[MenuChoice] = &[
    c(
        "off",
        "Off",
        "Saves GPU time and memory on Radeon cards",
        "Recommended",
    ),
    c("on", "On", "Enable ray tracing", ""),
    c("custom", "Custom", "Port custom ray-tracing settings", ""),
];

const PENGVIN_UPSCALER: &[MenuChoice] = &[
    c("dlss", "DLSS", "NVIDIA DLSS", "NVIDIA"),
    c("fsr4", "FSR 4", "AMD FSR 4 on RDNA 2+", "AMD RDNA 2+"),
    c("fsr3", "FSR 3.1", "AMD FSR 3.1", "AMD"),
    c("xess", "XeSS", "Intel XeSS", "Intel"),
    c("title", "Game default (TAAU)", "Keep the built-in TAAU", ""),
    c("off", "Off", "Native resolution", ""),
];

const PENGVIN_FRAMEGEN: &[MenuChoice] = &[
    c("off", "Off", "No generated frames", ""),
    c("fsr", "FSR", "AMD FidelityFX frame generation", "AMD"),
    c(
        "lite",
        "DLSS Lite",
        "Lighter DLSS frame generation, needs NVIDIA game files",
        "RTX 40/50",
    ),
    c(
        "full",
        "DLSS Full",
        "Full DLSS frame generation, needs NVIDIA game files",
        "RTX 40/50",
    ),
    c("xefg", "XeSS FG", "Intel XeSS frame generation", "Intel"),
    c("apex_nr", "APEX NR", "Experimental neural rendering", ""),
];

const DISPLAY_MODE: &[MenuChoice] = &[
    c(
        "borderless",
        "Borderless",
        "Fullscreen window, easy Alt+Tab",
        "Recommended",
    ),
    c("fullscreen", "Fullscreen", "Exclusive fullscreen", ""),
    c("windowed", "Windowed", "Windowed mode", ""),
];

const UPSCALER_SCALE_LARP: &[MenuChoice] = &[
    c("native", "Native", "No upscaling", "16 GB+"),
    c("ultra quality", "Ultra Quality", "Very close to native", ""),
    c(
        "quality",
        "Quality",
        "Best default for most cards",
        "12 GB+",
    ),
    c("balanced", "Balanced", "Sharpness and speed", "8 GB"),
    c("performance", "Performance", "Faster, softer", "6 GB"),
    c(
        "ultra performance",
        "Ultra Performance",
        "Fastest, softest",
        "",
    ),
    c("0.667", "Scale 0.667", "About 67% of native resolution", ""),
    c("0.58", "Scale 0.58", "AMER's 8 GB guidance", "8 GB"),
    c("0.50", "Scale 0.50", "50%, safest on 6 GB cards", "6 GB"),
];

const FRAME_GEN_LARP: &[MenuChoice] = &[
    c(
        "2x",
        "2×",
        "One generated frame per drawn frame",
        "RTX 40/50",
    ),
    c("3x", "3×", "Two generated frames per drawn frame", ""),
    c("4x", "4×", "Three generated frames", ""),
    c("5x", "5×", "Four generated frames", ""),
    c("6x", "6×", "Five generated frames", ""),
    c("off", "Off", "No frame generation", ""),
];

const FRAME_GENERATOR: &[MenuChoice] = &[
    c("dlss", "DLSS", "NVIDIA DLSS frame generation", "NVIDIA"),
    c("fsr", "FSR", "AMD FidelityFX frame generation", "AMD"),
    c("mvfg", "MVFG", "Multi-frame generation backend", ""),
    c("ditto", "DittoSR", "DittoSR frame generation", ""),
];

const REFLEX: &[MenuChoice] = &[
    c(
        "boost",
        "Boost",
        "Lowest latency; holds the card at its highest clock",
        "RTX 40/50",
    ),
    c("on", "On", "NVIDIA Reflex low-latency mode", "NVIDIA"),
    c("off", "Off", "Disable Reflex", ""),
];

const TEXTURE_DETAIL: &[MenuChoice] = &[
    c(
        "full",
        "Full",
        "Streamed textures at the title's detail",
        "12 GB+",
    ),
    c(
        "1 level down",
        "1 level down",
        "Coarser textures for cards whose memory fills",
        "8 GB",
    ),
    c(
        "2 levels down",
        "2 levels down",
        "Coarsest textures, lowest memory",
        "6 GB",
    ),
];

const DLSS_PRESET: &[MenuChoice] = &[
    c("default", "Default", "Driver default preset", ""),
    c(
        "k",
        "K",
        "Recommended preset for most RTX cards",
        "Recommended",
    ),
    c("m", "M", "High-end preset", "high-end"),
    c("j", "J", "Older preset", ""),
    c("l", "L", "Older preset", ""),
];

const CORES: &[MenuChoice] = &[
    c(
        "free",
        "Free cores",
        "Default on Intel hybrid CPUs",
        "Recommended",
    ),
    c("fast", "Fast cores", "Favour P-cores", ""),
    c(
        "title",
        "Title placement",
        "Keep the title's own placement",
        "",
    ),
    c("spread", "Spread", "Spread threads across cores", ""),
    c("tiers", "Three tiers", "Opt into three-tier placement", ""),
];

const THREADS: &[MenuChoice] = &[
    c("low", "Low", "Fewer compilation threads", "6 GB"),
    c("medium", "Medium", "Moderate compaction load", ""),
    c(
        "high",
        "High",
        "Recommended default (75% of cores)",
        "Recommended",
    ),
    c("max", "Max", "All available threads", "high-end"),
];

const PREWARM: &[MenuChoice] = &[
    c(
        "full",
        "Full",
        "Prewarm all shaders and pipelines at startup",
        "12 GB+",
    ),
    c(
        "essential",
        "Essential",
        "Only what early play needs, starts sooner",
        "8 GB",
    ),
];

const FRAME_PACING: &[MenuChoice] = &[
    c(
        "smooth",
        "Smooth",
        "Adapts to recent frame times",
        "Recommended",
    ),
    c("cap", "Cap", "Use the existing frame cap", ""),
    c("static", "Static", "Fixed pacing", ""),
];

const CONTROLS: &[MenuChoice] = &[
    c("auto", "Auto", "Follow the last device used", "Recommended"),
    c(
        "mnk",
        "Mouse + keyboard",
        "Force mouse and keyboard capture",
        "",
    ),
    c(
        "pad",
        "Controller",
        "Controller only; disables raw mouse capture",
        "",
    ),
];

const PROMPTS: &[MenuChoice] = &[
    c("auto", "Auto", "Follow the last device used", "Recommended"),
    c("xbox", "Xbox", "Xbox button prompts", ""),
    c(
        "playstation",
        "PlayStation",
        "PlayStation button prompts",
        "",
    ),
    c("keys", "Keyboard", "Keyboard key prompts", ""),
];

const DARNER_PROMPT: &[MenuChoice] = &[
    c("auto", "Auto", "Follow the pad that is plugged in", ""),
    c(
        "xbox",
        "Xbox",
        "Xbox button prompts (default)",
        "Recommended",
    ),
    c(
        "playstation",
        "PlayStation",
        "PlayStation button prompts",
        "",
    ),
    c("keyboard", "Keyboard", "Keyboard key prompts", ""),
];

const JAXE_RATES: &[MenuChoice] = &[
    c("0", "Uncapped", "No frame cap", ""),
    c("30", "30 fps", "The designed speed", "Recommended"),
    c("60", "60 fps", "Smooth and predictable", ""),
    c("120", "120 fps", "High refresh displays", ""),
];

const JAXE_SCALE: &[MenuChoice] = &[
    c(
        "0.6667",
        "Quality (0.6667)",
        "Sharpest upscale",
        "Recommended",
    ),
    c("0.58", "Balanced (0.58)", "Sharpness and speed", "8 GB"),
    c("0.5", "Performance (0.5)", "Fastest, softest", "6 GB"),
];

const JAXE_FG: &[MenuChoice] = &[c(
    "2x",
    "2×",
    "One generated frame between the game's own, needs FSR or XeSS",
    "",
)];

const KEY_PROMPT: &[MenuChoice] = &[
    c(
        "1",
        "Keyboard keys",
        "Prompts show the keyboard keys you bound",
        "",
    ),
    c(
        "0",
        "Controller icons",
        "Original controller icons (sends 0 explicitly)",
        "Recommended",
    ),
];

const TITLE_WATCHDOG: &[MenuChoice] = &[c(
    "0",
    "Disable watchdog",
    "Stops the 30 s watchdog quitting a long stall; a real hang then stays a hang",
    "",
)];

const LEONIDA_UPSCALE: &[MenuChoice] = &[
    c(
        "dlss",
        "DLSS",
        "NVIDIA DLSS files (run Get-NVIDIA-DLSS.cmd once)",
        "NVIDIA",
    ),
    c(
        "stretch",
        "Stretch",
        "Leave the picture scaled to the screen",
        "Recommended",
    ),
];

const JAXE_UPSCALER: &[MenuChoice] = &[
    c("fsr", "FSR", "AMD FidelityFX Super Resolution", "AMD"),
    c("xess", "XeSS", "Intel XeSS", "Intel"),
    c("off", "Off", "Native resolution", ""),
];

const JAXE_SERIES: &[MenuChoice] = &[c(
    "s",
    "Series S profile",
    "Lighter 8–12 GB console profile",
    "8–12 GB",
)];

const JAXE_FRAME_GENERATOR: &[MenuChoice] = &[
    c("fsr", "FSR", "AMD FidelityFX frame generation", "AMD"),
    c("xess", "XeSS", "Intel XeSS frame generation", "Intel"),
];

const JAXE_MESH: &[MenuChoice] = &[c(
    "exact",
    "Exact mesh counts",
    "Fixes RX 6000 driver crashes under load",
    "AMD RX 6000",
)];

const MOUSE_CAMERA: &[MenuChoice] = &[
    c("direct", "Direct", "1:1 native mouse look", "Recommended"),
    c(
        "stick",
        "Stick emulation",
        "Right-stick mouse emulation",
        "",
    ),
];

const PERF_OVERLAY: &[MenuChoice] = &[
    c("off", "Off", "Hidden (F9 toggles in game)", ""),
    c("mini", "Mini", "Smallest panel", "Recommended"),
    c("small", "Small", "Small panel", ""),
    c("1", "Medium", "Medium panel", ""),
];

const RT_ULTRA: &[MenuChoice] = &[
    c("off", "Off", "No ray tracing", "Recommended"),
    c("auto", "Auto", "Automatic denoiser", ""),
    c("crisp", "Crisp", "Crisp denoiser preset", ""),
    c("max", "Max", "Maximum quality", ""),
    c("raw", "Raw", "Raw denoiser preset", ""),
    c("rr", "Ray Reconstruction", "DLSS ray reconstruction", ""),
];

const RT_EXPERIMENTAL: &[MenuChoice] = &[
    c("off", "Off", "Disabled (safe)", "Recommended"),
    c("on", "On", "Experimental ray tracing", ""),
    c("default", "Default", "Port default", ""),
];

const RT_PROBES: &[MenuChoice] = &[
    c("32", "32 probes", "Best quality", "12 GB+"),
    c("16", "16 probes", "Balanced", ""),
    c("8", "8 probes", "Lowest memory", "8 GB"),
];

const LOD_SCALE: &[MenuChoice] = &[
    c("0.50", "0.50", "Close draw distance", "6 GB"),
    c("0.75", "0.75", "Reduced draw distance", "8 GB"),
    c("1.00", "1.00", "Game default", "12 GB+"),
    c("1.50", "1.50", "Extended draw distance", ""),
    c("2.00", "2.00", "Far draw distance", ""),
    c("3.00", "3.00", "Maximum draw distance", ""),
];

const LANGUAGE: &[MenuChoice] = &[
    c("auto", "Auto", "Follow Windows", "Recommended"),
    c("en", "English", "", ""),
    c("de", "Deutsch", "", ""),
    c("fr", "Français", "", ""),
    c("es", "Español", "", ""),
    c("pl", "Polski", "", ""),
    c("pt-BR", "Português (BR)", "", ""),
    c("tr", "Türkçe", "", ""),
    c("zh-CN", "简体中文", "", ""),
    c("zh-TW", "繁體中文", "", ""),
];

const MOUSE_SENS: &[MenuChoice] = &[
    c("0.5", "0.5×", "Slow look", ""),
    c("0.75", "0.75×", "Slightly slow", ""),
    c("1.0", "1.0×", "Default", "Recommended"),
    c("1.25", "1.25×", "Slightly fast", ""),
    c("1.5", "1.5×", "Fast", ""),
    c("2.0", "2.0×", "Very fast", ""),
];

const EXPOSURE: &[MenuChoice] = &[
    c("-1.0", "-1.0 EV", "Darker", ""),
    c("-0.5", "-0.5 EV", "Slightly darker", ""),
    c("0.0", "0.0 EV", "Default", "Recommended"),
    c("0.5", "+0.5 EV", "Slightly brighter", ""),
    c("1.0", "+1.0 EV", "Brighter", ""),
];

const SKIP_BINK: &[MenuChoice] = &[
    c(
        "1",
        "One-shot intros",
        "Skip logos and one-time intros",
        "Recommended",
    ),
    c(
        "all",
        "All movies",
        "Also skip looping menu backgrounds",
        "",
    ),
];

const FG_BACKEND: &[MenuChoice] = &[
    c("ngx", "NGX", "LARP's own DLSS path", "Recommended"),
    c(
        "streamline",
        "Streamline",
        "NVIDIA Streamline opt-in path",
        "",
    ),
];

const SL_BUFFERS: &[MenuChoice] = &[
    c("2", "2 buffers", "Lowest latency", "Recommended"),
    c("3", "3 buffers", "Balanced", ""),
    c("4", "4 buffers", "Default", ""),
    c("6", "6 buffers", "Smoother pacing", ""),
    c("8", "8 buffers", "Maximum buffering", ""),
];

const XESS_FG: &[MenuChoice] = &[
    c("off", "Off", "Disabled", "Recommended"),
    c("2", "2×", "2× generated frames", ""),
    c("3", "3×", "3× generated frames", ""),
    c("4", "4×", "4× generated frames", ""),
];

const DARK_TITLE: &[MenuChoice] = &[
    c("auto", "Auto", "Follow Windows theme", "Recommended"),
    c("1", "Dark", "Force dark title bar", ""),
    c("0", "Light", "Force light title bar", ""),
];

const DS_TRIGGERS: &[MenuChoice] = &[
    c("auto", "Auto", "Automatic", "Recommended"),
    c("on", "On", "Adaptive triggers over USB and Bluetooth", ""),
    c("off", "Off", "Disabled", ""),
];

const DS_HAPTICS: &[MenuChoice] = &[
    c("auto", "Auto", "Automatic", "Recommended"),
    c("on", "On", "Route haptics to the actuators", ""),
    c("off", "Off", "Disabled", ""),
];

const LIGHTBAR: &[MenuChoice] = &[
    c(
        "game",
        "Game controlled",
        "The title controls the lightbar",
        "Recommended",
    ),
    c("off", "Off", "Lightbar off", ""),
    c("red", "Red", "", ""),
    c("green", "Green", "", ""),
    c("blue", "Blue", "", ""),
    c("cyan", "Cyan", "", ""),
    c("magenta", "Magenta", "", ""),
    c("yellow", "Yellow", "", ""),
    c("white", "White", "", ""),
];

const TRIGGER_RUMBLE: &[MenuChoice] = &[
    c(
        "vibration",
        "Vibration",
        "Dynamic 28–80 Hz (default)",
        "Recommended",
    ),
    c("wall", "Wall", "Rigid wall simulation", ""),
];

const MFG_UNLOCKER: &[MenuChoice] = &[
    c(
        "auto",
        "Auto",
        "Enable 3×–6× DLSS MFG on RTX 40+ and load unlockers when found",
        "RTX 40+",
    ),
    c("1", "On", "Enable built-in MFG unlocker", "RTX 30/40"),
    c("0", "Off", "Disabled", ""),
];

const AGILITY: &[MenuChoice] = &[
    c(
        "0",
        "Skip bundled Agility SDK",
        "Run on Windows' own D3D12 runtime",
        "",
    ),
    c(
        "1",
        "Use bundled Agility SDK",
        "Default bundled runtime",
        "Recommended",
    ),
];

const VICTORY_ON_OFF: &[MenuChoice] = &[
    c("1", "On", "Enabled", "Recommended"),
    c("0", "Off", "Disabled", ""),
];

const VICTORY_LEVELS: &[MenuChoice] = &[
    c("auto", "Auto", "Only for cards up to 8 GB", "Recommended"),
    c(
        "1",
        "On",
        "Always use on-demand texture levels, saves 2–3 GB VRAM",
        "",
    ),
    c("0", "Off", "Full texture detail levels", "12 GB+"),
];

const AMER_GPU: &[MenuChoice] = &[
    c(
        "nort",
        "No-RT runtime",
        "GTX 16xx or RTX with ray tracing off",
        "",
    ),
    c(
        "legacy",
        "Legacy runtime",
        "Experimental GTX 10xx compatibility runtime",
        "",
    ),
];

const AMER_VRAM: &[MenuChoice] = &[
    c("8", "8 GB optimizer", "Card budget 6400 MB", "8 GB"),
    c("off", "Optimizer off", "For 12 GB+ cards", "12 GB+"),
];

const AMER_CONSOLE: &[MenuChoice] = &[c(
    "series-x",
    "Series X",
    "Start as Series X for 16 GB+ cards",
    "16 GB+",
)];

const STREAM_BUDGET: &[MenuChoice] = &[
    c("1536", "1536 MB", "Tight budget for 6 GB cards", "6 GB"),
    c("2048", "2048 MB", "Safe budget for 8 GB cards", "8 GB"),
    c("2560", "2560 MB", "Moderate budget", ""),
    c("3072", "3072 MB", "Roomy budget", ""),
    c("4096", "4096 MB", "Large budget", ""),
];

const CARD_BUDGET: &[MenuChoice] = &[
    c("4096", "4096 MB", "4 GB card budget", ""),
    c("6144", "6144 MB", "6 GB card budget", "6 GB"),
    c("8192", "8192 MB", "8 GB card budget", "8 GB"),
    c("12288", "12288 MB", "12 GB card budget", "12 GB"),
    c("16384", "16384 MB", "16 GB card budget", "16 GB+"),
];

const NUM_8: &[MenuChoice] = &[
    c("4", "4", "", ""),
    c("8", "8", "", "Recommended"),
    c("12", "12", "", ""),
    c("25", "25", "", ""),
];
const NUM_CACHE: &[MenuChoice] = &[
    c("0", "Off", "", ""),
    c("64", "64 MB", "", ""),
    c("128", "128 MB", "", ""),
    c("192", "192 MB", "", "Recommended"),
    c("256", "256 MB", "", ""),
    c("512", "512 MB", "", ""),
];
const NUM_STAGING: &[MenuChoice] = &[
    c("16", "16 MB", "", ""),
    c("32", "32 MB", "", "Recommended"),
    c("64", "64 MB", "", ""),
    c("128", "128 MB", "", ""),
    c("256", "256 MB", "", ""),
];
const NUM_STACK: &[MenuChoice] = &[
    c("0", "2 MiB", "Minimal", ""),
    c("32", "32 MiB", "", ""),
    c("64", "64 MiB", "", "Recommended"),
    c("128", "128 MiB", "", ""),
];
const NUM_REFRESH: &[MenuChoice] = &[
    c("60", "60 Hz", "", ""),
    c("120", "120 Hz", "", "Recommended"),
    c("144", "144 Hz", "", ""),
    c("165", "165 Hz", "", ""),
    c("240", "240 Hz", "", ""),
];
const NUM_HDR_NITS: &[MenuChoice] = &[
    c("400", "400 nits", "", ""),
    c("600", "600 nits", "", ""),
    c("1000", "1000 nits", "", "Recommended"),
    c("1500", "1500 nits", "", ""),
    c("2000", "2000 nits", "", ""),
];
const NUM_PAPER_WHITE: &[MenuChoice] = &[
    c("80", "80 nits", "", ""),
    c("100", "100 nits", "", ""),
    c("150", "150 nits", "", "Recommended"),
    c("200", "200 nits", "", ""),
    c("300", "300 nits", "", ""),
    c("400", "400 nits", "", ""),
];
const NUM_GAIN: &[MenuChoice] = &[
    c("4.0", "4 dB", "", ""),
    c("6.0", "6 dB", "", ""),
    c("8.0", "8 dB", "", "Recommended"),
    c("10.0", "10 dB", "", ""),
    c("12.0", "12 dB", "", ""),
];
const CAMERA_SENS: &[MenuChoice] = &[
    c("0.001", "0.0010", "", ""),
    c("0.0015", "0.0015", "Default", "Recommended"),
    c("0.002", "0.0020", "", ""),
    c("0.0025", "0.0025", "", ""),
];
const SHARPENING: &[MenuChoice] = &[
    c("off", "Off", "", ""),
    c("0.25", "0.25", "", ""),
    c("0.5", "0.5", "", "Recommended"),
    c("0.75", "0.75", "", ""),
    c("1.0", "1.0", "", ""),
];

const LMB_PROFILES: &[MenuChoice] = &[
    c(
        "high-end-pc",
        "High-end PC",
        "For 24 GB+ cards and fast CPUs",
        "high-end",
    ),
    c("series-x", "Series X", "Full 16 GB+ profile", "16 GB+"),
    c("ps5-pro", "PS5 Pro", "PS5 Pro profile", ""),
    c("series-s", "Series S", "8–12 GB profile", "8–12 GB"),
    c("low-end", "Low-end", "6 GB cards", "6 GB"),
    c(
        "auto",
        "Auto",
        "Let the package pick on first run from VRAM",
        "Recommended",
    ),
];
const VODKA_PROFILES: &[MenuChoice] = &[c(
    "s",
    "Series S profile",
    "Uses less memory, safer on 8 or 12 GB cards",
    "8–12 GB",
)];
const CNF_PROFILES: &[MenuChoice] = &[c(
    "x",
    "Series X profile",
    "Runs the full Series X profile; off keeps the lighter Series S profile for 8–12 GB cards",
    "16 GB+",
)];
const SUBRENDER_WORKERS: &[MenuChoice] = &[
    c(
        "auto",
        "Auto",
        "Picks a safe worker count for your CPU threads",
        "Recommended",
    ),
    c("5", "5 workers", "For 8–12 thread CPUs", ""),
    c("6", "6 workers", "", ""),
    c("8", "8 workers", "Title default", ""),
    c("4", "4 workers", "Fewest async workers", ""),
];
const GUARD_HOT: &[MenuChoice] = &[
    c(
        "20",
        "20 ms",
        "Default under Wine, smoother re-writes",
        "Recommended",
    ),
    c("0", "0 ms", "Never keep a guarded page unguarded", ""),
    c("10", "10 ms", "", ""),
    c("40", "40 ms", "", ""),
];
const CPU_VARIANTS: &[MenuChoice] = &[
    c("x86-64-v3", "x86-64-v3", "Modern CPU binary", "Recommended"),
    c(
        "znver5",
        "Zen 5",
        "AMD Zen 5 optimised binary",
        "Ryzen Zen 5",
    ),
];
const FRAME_RATES: &[MenuChoice] = &[
    c("30", "30 fps", "Console pace", "6 GB"),
    c("40", "40 fps", "", ""),
    c("60", "60 fps", "Smooth and predictable", "Recommended"),
    c("90", "90 fps", "", ""),
    c("120", "120 fps", "High refresh displays", "high-end"),
    c("144", "144 fps", "", ""),
    c("240", "240 fps", "", ""),
];

const VICTORY_BLOCK_ROOM: &[MenuChoice] = &[
    c("192", "192 MB", "Room budget for a 6 GB card", "6 GB"),
    c("256", "256 MB", "Room budget for 8 GB cards", "8 GB"),
    c("384", "384 MB", "Room budget for 12 GB+ cards", "12 GB+"),
];
const VICTORY_TRIM_MB: &[MenuChoice] = &[
    c(
        "1200",
        "1200 MB",
        "Trim when free RAM drops below 1.2 GB",
        "16 GB",
    ),
    c(
        "2400",
        "2400 MB",
        "Trim at a higher free-RAM line",
        "32 GB+",
    ),
    c("4096", "4096 MB", "Trim early", ""),
];
const VICTORY_WAIT: &[MenuChoice] = &[
    c("0", "0 ms", "Never wait", ""),
    c("8", "8 ms", "Balanced", "12 GB+"),
    c(
        "25",
        "25 ms",
        "Wait up to 25 ms, smoother hitches on low memory",
        "6–8 GB",
    ),
];
const VICTORY_LOWEST: &[MenuChoice] = &[
    c(
        "0",
        "High priority",
        "Compile threads at higher priority",
        "Recommended",
    ),
    c("1", "Normal priority", "Default priority", ""),
];
const MINIXS_FPS: &[MenuChoice] = &[
    c("30", "30 fps", "Console pace", "6 GB"),
    c("60", "60 fps", "Smooth and predictable", "Recommended"),
    c("90", "90 fps", "", ""),
    c("120", "120 fps", "High refresh displays", "high-end"),
];

/// Curated human-readable choices for a flag key. Keys match the recipe's `key` field.
pub fn catalog_for(key: &str) -> Option<&'static [MenuChoice]> {
    let key = key.trim();
    Some(match key {
        "--console" | "--console {value}" | "--set title.console={value}" | "LARP_CONSOLE" => {
            CONSOLE_MODEL
        }
        "--unimplemented" => UNIMPLEMENTED,
        "--res {value}" => RES_VICTORY,
        "--dlss {value}" => DLSS_MODES,
        "--fsr {value}" => FSR_MODES,
        "--framegen {value}" => FRAMEGEN,
        "--fg-type {value}" => FG_TYPE,
        "--fps {value}" => FPS_CAP,
        "--precompile {value}" => PRECOMPILE,
        "--stream-budget" | "LARP_STREAM_BUDGET" | "AMER_STREAM_BUDGET" => STREAM_BUDGET,
        "--card-budget" => CARD_BUDGET,
        "--set display.output={value}" | "LARP_RESOLUTION" => OUTPUT_SIZES,
        "--set display.upscaler={value}" => PENGVIN_UPSCALER,
        "--set display.upscaler_quality={value}" => PENGVIN_UPSCALER_QUALITY,
        "--set display.frame_generation={value}" => PENGVIN_FRAMEGEN,
        "--set display.ray_tracing={value}" => PENGVIN_RT,
        "--set VICTORY_POOL_SMALL={value}"
        | "--set VICTORY_TRIM={value}"
        | "--set VICTORY_SLOT_EVICT={value}"
        | "--set VICTORY_PREFETCH_COLD={value}"
        | "VICTORY_POOL_SMALL"
        | "VICTORY_TRIM"
        | "VICTORY_SLOT_EVICT"
        | "VICTORY_PREFETCH_COLD" => VICTORY_ON_OFF,
        "--set VICTORY_LEVELS_ON_DEMAND={value}" | "VICTORY_LEVELS_ON_DEMAND" => VICTORY_LEVELS,
        "--set VICTORY_BLOCK_ROOM_MB={value}" | "VICTORY_BLOCK_ROOM_MB" => VICTORY_BLOCK_ROOM,
        "--set VICTORY_TRIM_MB={value}" | "VICTORY_TRIM_MB" => VICTORY_TRIM_MB,
        "--set VICTORY_PIPELINE_WAIT_MS={value}" | "VICTORY_PIPELINE_WAIT_MS" => VICTORY_WAIT,
        "--set VICTORY_PIPELINE_LOWEST={value}" | "VICTORY_PIPELINE_LOWEST" => VICTORY_LOWEST,
        "MINIXS_FPS" => MINIXS_FPS,
        "LMB_PROFILE" => LMB_PROFILES,
        "VODKA_PROFILE" => VODKA_PROFILES,
        "CNF_PROFILE" | "CNF_AMD_PROFILE" => CNF_PROFILES,
        "LARP_SUBRENDER_WORKERS" => SUBRENDER_WORKERS,
        "LARP_GUARD_HOT" => GUARD_HOT,
        "LARP_CPU_VARIANT" => CPU_VARIANTS,
        "LARP_FRAME_RATE" => FRAME_RATES,
        "LARP_DISPLAY_MODE" => DISPLAY_MODE,
        "LARP_DISPLAY_REFRESH" => NUM_REFRESH,
        "LARP_UPSCALER" => UPSCALER,
        "LARP_UPSCALER_SCALE" => UPSCALER_SCALE_LARP,
        "LARP_SHARPENING" => SHARPENING,
        "LARP_FRAME_GENERATION" => FRAME_GEN_LARP,
        "LARP_FRAME_GENERATOR" => FRAME_GENERATOR,
        "LARP_REFLEX" => REFLEX,
        "LARP_TEXTURE_DETAIL" => TEXTURE_DETAIL,
        "LARP_DLSS_PRESET" => DLSS_PRESET,
        "LARP_MFG_UNLOCKER" => MFG_UNLOCKER,
        "LARP_CORES" => CORES,
        "LARP_PRELOAD_THREADS" => THREADS,
        "LARP_PREWARM_TIER" => PREWARM,
        "LARP_FRAME_PACING" => FRAME_PACING,
        "LARP_CONTROLS" | "DARNER_CONTROLS" => CONTROLS,
        "LARP_PROMPTS" => PROMPTS,
        "DARNER_PROMPTS" => DARNER_PROMPT,
        "KEY_PROMPTS" => KEY_PROMPT,
        "LARP_TITLE_WATCHDOG" => TITLE_WATCHDOG,
        "GIMZZY_RESOLUTION" | "JAXE_RESOLUTION" => OUTPUT_SIZES,
        "LEONIDA_UPSCALE" => LEONIDA_UPSCALE,
        "LEONIDA_FRAME_GEN" => FRAMEGEN,
        "JAXE_CONSOLE" => JAXE_SERIES,
        "JAXE_CONTROLS" => CONTROLS,
        "JAXE_DISPLAY_MODE" => DISPLAY_MODE,
        "JAXE_FRAME_GENERATION" => JAXE_FG,
        "JAXE_FRAME_GENERATOR" => JAXE_FRAME_GENERATOR,
        "JAXE_FRAME_RATE" => JAXE_RATES,
        "JAXE_PRELOAD_THREADS" => THREADS,
        "JAXE_UPSCALER" => JAXE_UPSCALER,
        "JAXE_UPSCALER_SCALE" => JAXE_SCALE,
        "JAXE_MESH_COUNTS" => JAXE_MESH,
        "LARP_MOUSE_CAMERA" => MOUSE_CAMERA,
        "LARP_PERF_OVERLAY" => PERF_OVERLAY,
        "LARP_RT_ULTRA" => RT_ULTRA,
        "LARP_RT_EXPERIMENTAL" => RT_EXPERIMENTAL,
        "LARP_RT_Q3_PROBES" => RT_PROBES,
        "LARP_LOD_SCALE_DEFAULT" => LOD_SCALE,
        "LARP_LANGUAGE" => LANGUAGE,
        "LARP_MOUSE_SENS" => MOUSE_SENS,
        "LARP_EXPOSURE" => EXPOSURE,
        "LARP_SKIP_BINK" => SKIP_BINK,
        "LARP_FG_BACKEND" => FG_BACKEND,
        "LARP_SL_BUFFERS" => SL_BUFFERS,
        "LARP_XESS_FG" => XESS_FG,
        "LARP_DARK_TITLE" => DARK_TITLE,
        "LARP_DS_TRIGGERS" => DS_TRIGGERS,
        "LARP_DS_HAPTICS" => DS_HAPTICS,
        "LARP_DS_LIGHTBAR" => LIGHTBAR,
        "LARP_DS_TRIGGER_RUMBLE" => TRIGGER_RUMBLE,
        "LARP_AGILITY" => AGILITY,
        "LARP_HDR_MAX_NITS" => NUM_HDR_NITS,
        "LARP_HDR_PAPER_WHITE" => NUM_PAPER_WHITE,
        "LARP_HAPTICS_GAIN_DB" => NUM_GAIN,
        "LARP_MOUSE_CAMERA_SENS" => CAMERA_SENS,
        "LARP_PIPELINE_WAIT_MS" => NUM_8,
        "LARP_INFLATE_CACHE_MB" => NUM_CACHE,
        "LARP_DSTORAGE_STAGING_MB" => NUM_STAGING,
        "LARP_WORKER_STACK_MB" => NUM_STACK,
        "AMER_GPU_MODE" => AMER_GPU,
        "AMER_VRAM_MODE" => AMER_VRAM,
        "AMER_CONSOLE" => AMER_CONSOLE,
        "LARP_PLATFORM" => CONSOLE_MODEL,
        _ => return None,
    })
}

/// Resolves a flag's current (checked, value) like the launch engine does.
pub fn resolve_state(flag: &FlagSpec, options: &Map<String, Value>) -> (bool, Option<String>) {
    let key = flag.key.trim();
    let text = |value: &Value| -> Option<String> {
        match value {
            Value::Null => None,
            Value::String(s) => Some(s.clone()),
            Value::Bool(b) => Some(if *b { "1" } else { "0" }.to_owned()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    };
    let default_text = text(&flag.default);
    let checked = match options.get(key).and_then(text) {
        Some(stored) => stored == "1",
        None => default_text.as_deref().is_some_and(|value| {
            value == "1"
                || value.eq_ignore_ascii_case("true")
                || ((flag.kind.eq_ignore_ascii_case("Env")
                    || flag.kind.eq_ignore_ascii_case("Ini")
                    || flag.kind.eq_ignore_ascii_case("Language"))
                    && !value.trim().is_empty())
        }),
    };
    let stored_value = options.get(&format!("{key}:value")).and_then(text);
    let model_value = text(&flag.value);
    let value = match stored_value {
        Some(stored) => Some(stored),
        None => {
            if model_value
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
                && default_text
                    .as_deref()
                    .map(str::trim)
                    .map(str::is_empty)
                    .unwrap_or(true)
            {
                model_value
            } else if default_text
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty())
            {
                default_text
            } else {
                model_value
            }
        }
    };
    let value = if flag.kind.eq_ignore_ascii_case("Switch") {
        None
    } else {
        value
    };
    (checked, value)
}

fn flag_text(flag: &FlagSpec, which: &str) -> String {
    let value = match which {
        "value" => &flag.value,
        "default" => &flag.default,
        "off" => &flag.off_value,
        _ => &Value::Null,
    };
    match value {
        Value::String(s) => s.trim().to_owned(),
        Value::Bool(b) => if *b { "1" } else { "0" }.to_owned(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// True when the option is a simple on/off switch rather than a value picker.
pub fn is_toggle(flag: &FlagSpec) -> bool {
    let kind = flag.kind.trim();
    if kind.eq_ignore_ascii_case("Switch") {
        return true;
    }
    if kind.eq_ignore_ascii_case("Ini") {
        return false;
    }
    if !kind.eq_ignore_ascii_case("Env") {
        return false;
    }
    if own_choices(flag).is_some() || catalog_for(&flag.key).is_some() {
        return false;
    }
    if !flag_text(flag, "off").is_empty() {
        return true;
    }
    let value = flag_text(flag, "value");
    let default = flag_text(flag, "default");
    if value.is_empty() && default.is_empty() {
        let haystack = format!(
            "{} {} {}",
            flag.key.to_lowercase(),
            flag.label.to_lowercase(),
            flag.desc.to_lowercase()
        );
        let looks_like_path = haystack.contains("dir")
            || haystack.contains("home")
            || haystack.contains("path")
            || haystack.contains("folder");
        return !looks_like_path;
    }
    let on_like = |text: &str| {
        text == "1" || text.eq_ignore_ascii_case("true") || text.eq_ignore_ascii_case("on")
    };
    on_like(&value) || on_like(&default)
}

/// Curated choices for a flag, if any. Switches are rendered as toggles instead.
pub fn choices_for(flag: &FlagSpec) -> Option<Vec<MenuChoice>> {
    own_choices(flag).or_else(|| catalog_for(&flag.key).map(<[_]>::to_vec))
}

/// The choices a recipe names itself, as `value` or `value|Label`. Forks read the same option
/// differently, so these come before the shared lists.
pub(crate) fn own_choices(flag: &FlagSpec) -> Option<Vec<MenuChoice>> {
    let list = flag.extra.get("choices")?.as_array()?;
    Some(
        list.iter()
            .filter_map(Value::as_str)
            .map(|text| {
                let (value, label) = text.split_once('|').unwrap_or((text, text));
                MenuChoice {
                    value: Cow::Owned(value.to_owned()),
                    label: Cow::Owned(label.to_owned()),
                    hint: "",
                    tag: "",
                }
            })
            .collect(),
    )
}

/// A recommended launch-option map plus the headline decisions to show in the UI.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recommendation {
    pub options: BTreeMap<String, String>,
    pub summary: Vec<(String, String)>,
}

pub(crate) fn vendor(rig: &Rig) -> &'static str {
    let text = format!("{} {}", rig.gpu_vendor, rig.gpu_name)
        .trim()
        .to_ascii_uppercase();
    if text.contains("NVIDIA")
        || text.contains("RTX")
        || text.contains("GTX")
        || text.contains("GEFORCE")
    {
        "NVIDIA"
    } else if text.contains("AMD") || text.contains("RADEON") || text.contains("RX ") {
        "AMD"
    } else if text.contains("INTEL") || text.contains("ARC") {
        "INTEL"
    } else {
        ""
    }
}

/// The series of an NVIDIA RTX card: 20, 30, 40 or 50.
pub(crate) fn rtx_series(rig: &Rig) -> Option<u8> {
    let name = rig.gpu_name.to_ascii_uppercase();
    let number: String = name
        .split_once("RTX ")?
        .1
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let series = number.get(..2)?.parse::<u8>().ok()? / 10 * 10;
    (vendor(rig) == "NVIDIA" && matches!(series, 20..=50)).then_some(series)
}

pub(crate) fn is_rtx_40_or_50(rig: &Rig) -> bool {
    let text = rig.gpu_name.to_ascii_uppercase();
    text.contains("RTX 40")
        || text.contains("RTX 50")
        || text.contains("RTX 4")
        || text.contains("RTX 5")
}

fn is_rtx_30(rig: &Rig) -> bool {
    let text = rig.gpu_name.to_ascii_uppercase();
    text.contains("RTX 30") || text.contains("RTX 3")
}

fn is_gtx_10(rig: &Rig) -> bool {
    rig.gpu_name.to_ascii_uppercase().contains("GTX 10")
}

fn is_gtx_16(rig: &Rig) -> bool {
    let text = rig.gpu_name.to_ascii_uppercase();
    text.contains("GTX 16") || text.contains("GTX 1650") || text.contains("GTX 1660")
}

/// Picks the best documented options for the detected hardware. Only keys present in the
/// recipe are written, so the same logic works for Whiskey, VODKA, larp-more-better, PengVIn,
/// Darner, Larpcity, VIctory lowmem and AMER.
pub fn recommended_for(recipe: &Recipe, rig: &Rig) -> Recommendation {
    let mut out = Recommendation::default();
    let vendor = vendor(rig);
    let vram = rig.vram_gb.max(0);
    let ram = rig.ram_gb.max(0);
    let low_mem = vram > 0 && vram <= 8;
    let has = |key: &str| recipe.flags.iter().any(|flag| flag.key.trim() == key);
    let flag_of = |key: &str| recipe.flags.iter().find(|flag| flag.key.trim() == key);
    let overall = |value: &str, map: &mut BTreeMap<String, String>, key: &str| {
        map.insert(key.to_owned(), "1".to_owned());
        map.insert(format!("{key}:value"), value.to_owned());
    };
    let flag_on = |map: &mut BTreeMap<String, String>, key: &str, on: bool| {
        map.insert(key.to_owned(), if on { "1" } else { "0" }.to_owned());
    };
    let mut note = |label: &str, choice: &str| {
        out.summary.push((label.to_owned(), choice.to_owned()));
    };
    let is_ini =
        |key: &str| flag_of(key).is_some_and(|flag| flag.kind.trim().eq_ignore_ascii_case("Ini"));

    // CNF 2.0's settings.ini options.
    if is_ini("upscaler") {
        let upscaler = if vendor == "NVIDIA" && rig.gpu_name.to_ascii_uppercase().contains("RTX") {
            "dlss"
        } else {
            "fsr"
        };
        overall(upscaler, &mut out.options, "upscaler");
        note(
            "Upscaler",
            if upscaler == "dlss" {
                "DLSS (NVIDIA)"
            } else {
                "FSR"
            },
        );
    }
    if is_ini("upscaler_quality") {
        let quality = if vram > 0 && vram <= 6 {
            "performance"
        } else if low_mem {
            "balanced"
        } else {
            "quality"
        };
        overall(quality, &mut out.options, "upscaler_quality");
        note(
            "Upscaling quality",
            match quality {
                "performance" => "Performance",
                "balanced" => "Balanced",
                _ => "Quality",
            },
        );
    }
    if is_ini("frame_rate_cap") {
        overall("60", &mut out.options, "frame_rate_cap");
        note("FPS limit", "60");
    }
    if is_ini("frame_generation") {
        let frames = is_rtx_40_or_50(rig) && vram >= 12;
        overall(
            if frames { "2x" } else { "off" },
            &mut out.options,
            "frame_generation",
        );
        note("Frame Generation", if frames { "2x" } else { "Off" });
    }
    if is_ini("frame_generator") {
        overall("auto", &mut out.options, "frame_generator");
    }
    if is_ini("reflex") && vendor == "NVIDIA" {
        overall("on", &mut out.options, "reflex");
        note("NVIDIA Reflex", "On");
    }

    // Console profile.
    let series_x = vram >= 16;
    for key in [
        "--console",
        "--console {value}",
        "--set title.console={value}",
    ] {
        if flag_of(key).is_some() {
            let value = if series_x { "series-x" } else { "series-s" };
            overall(value, &mut out.options, key);
            note(
                "Console profile",
                if series_x {
                    "Series X (full)"
                } else {
                    "Series S (lighter)"
                },
            );
        }
    }
    if has("LMB_PROFILE") {
        let value = if vram >= 24 {
            "high-end-pc"
        } else if vram >= 16 {
            "series-x"
        } else if vram <= 6 {
            "low-end"
        } else {
            "series-s"
        };
        overall(value, &mut out.options, "LMB_PROFILE");
        let label = catalog_for("LMB_PROFILE")
            .and_then(|choices| choices.iter().find(|choice| choice.value == value))
            .map_or(value, |choice| &*choice.label);
        note("Hardware profile", label);
    }
    if let Some(flag) = flag_of("LARP_PROFILE") {
        let value = if vram >= 16 { "series-x" } else { "series-s" };
        overall(value, &mut out.options, "LARP_PROFILE");
        let _ = flag;
        note(
            "Hardware profile",
            if vram >= 16 { "Series X" } else { "Series S" },
        );
    }
    if has("VODKA_PROFILE") && vram > 0 && vram <= 12 {
        overall("s", &mut out.options, "VODKA_PROFILE");
        note("Profile", "Series S (safer on 8–12 GB)");
    }
    for key in ["CNF_PROFILE", "CNF_AMD_PROFILE"] {
        if has(key) {
            out.options
                .insert(key.to_owned(), if series_x { "1" } else { "0" }.to_owned());
            note(
                "Profile",
                if series_x {
                    "Series X (16 GB+)"
                } else {
                    "Series S (8–12 GB)"
                },
            );
        }
    }
    if has("MINIXS_SERIES_X") {
        out.options.insert(
            "MINIXS_SERIES_X".to_owned(),
            if series_x { "1" } else { "0" }.to_owned(),
        );
        note("Profile", if series_x { "Series X" } else { "Series S" });
    }
    if has("AMER_CONSOLE") && series_x {
        overall("series-x", &mut out.options, "AMER_CONSOLE");
        note("Profile", "Series X (16 GB+)");
    }

    // Upscaler selection.
    let upscaler_for = |vendor: &str, pengvin: bool| match vendor {
        "NVIDIA" => "dlss",
        "AMD" => {
            if pengvin {
                "fsr4"
            } else {
                "fsr"
            }
        }
        "INTEL" => "xess",
        _ => {
            if pengvin {
                "title"
            } else {
                ""
            }
        }
    };
    if has("LARP_UPSCALER") {
        let value = upscaler_for(vendor, false);
        if !value.is_empty() {
            overall(value, &mut out.options, "LARP_UPSCALER");
            note(
                "Upscaler",
                match value {
                    "dlss" => "DLSS (NVIDIA)",
                    "fsr" => "FSR (AMD)",
                    "xess" => "XeSS (Intel)",
                    _ => value,
                },
            );
        }
    }
    if has("--set display.upscaler={value}") {
        let value = upscaler_for(vendor, true);
        overall(value, &mut out.options, "--set display.upscaler={value}");
        note(
            "Upscaler",
            match value {
                "dlss" => "DLSS (NVIDIA)",
                "fsr4" => "FSR 4 (AMD)",
                "xess" => "XeSS (Intel)",
                _ => "Game default (TAAU)",
            },
        );
    }
    if has("AMER_VRAM_MODE") {
        if (7..12).contains(&vram) {
            overall("8", &mut out.options, "AMER_VRAM_MODE");
            note("VRAM profile", "8 GB optimizer");
        } else if vram >= 12 {
            overall("off", &mut out.options, "AMER_VRAM_MODE");
            note("VRAM profile", "Optimizer off (12 GB+)");
        }
    }
    if has("AMER_GPU_MODE") {
        if is_gtx_10(rig) {
            overall("legacy", &mut out.options, "AMER_GPU_MODE");
            note("GPU runtime", "Legacy GTX 10xx");
        } else if is_gtx_16(rig) {
            overall("nort", &mut out.options, "AMER_GPU_MODE");
            note("GPU runtime", "No-RT (GTX 16xx)");
        }
    }
    if has("LARP_UPSCALER_SCALE") {
        let value = if has("AMER_VRAM_MODE") {
            if vram > 0 && vram <= 6 {
                "0.50"
            } else if vram <= 8 {
                "0.58"
            } else {
                "0.667"
            }
        } else if vram > 0 && vram <= 8 {
            "balanced"
        } else if vram >= 24 {
            "ultra quality"
        } else {
            "quality"
        };
        overall(value, &mut out.options, "LARP_UPSCALER_SCALE");
        note(
            "Upscaler quality",
            match value {
                "balanced" => "Balanced",
                "ultra quality" => "Ultra Quality",
                "0.50" => "Scale 0.50",
                "0.58" => "Scale 0.58",
                "0.667" => "Scale 0.667",
                _ => "Quality",
            },
        );
    }
    if has("--set display.upscaler_quality={value}") {
        let value = if low_mem {
            "balanced"
        } else if vram >= 24 {
            "ultra_quality"
        } else {
            "quality"
        };
        overall(
            value,
            &mut out.options,
            "--set display.upscaler_quality={value}",
        );
        note(
            "Upscaler quality",
            match value {
                "balanced" => "Balanced",
                "ultra_quality" => "Ultra Quality",
                _ => "Quality",
            },
        );
    }
    if has("--dlss {value}") {
        let value = if vendor != "NVIDIA" {
            "off"
        } else if low_mem {
            "balanced"
        } else if vram >= 24 {
            "dlaa"
        } else {
            "quality"
        };
        overall(value, &mut out.options, "--dlss {value}");
        note(
            "DLSS mode",
            match value {
                "off" => "Off (not NVIDIA)",
                "balanced" => "Balanced",
                "dlaa" => "DLAA",
                _ => "Quality",
            },
        );
    }
    // Frame generation: only where the card clearly supports it.
    if has("LARP_FRAME_GENERATION") {
        if vendor == "NVIDIA" && is_rtx_40_or_50(rig) {
            overall("2x", &mut out.options, "LARP_FRAME_GENERATION");
            note("Frame generation", "2× (RTX 40/50)");
        } else if vendor == "AMD" && vram >= 12 && has("LARP_FRAME_GENERATOR") {
            overall("2x", &mut out.options, "LARP_FRAME_GENERATION");
            note("Frame generation", "2× (FSR)");
        }
    }
    if has("--framegen {value}") && vendor == "NVIDIA" && is_rtx_40_or_50(rig) {
        overall("2", &mut out.options, "--framegen {value}");
        note("Frame generation", "2× DLSS");
    }
    if has("--set display.frame_generation={value}") {
        let value = match vendor {
            "NVIDIA" if is_rtx_40_or_50(rig) => "full",
            "AMD" if vram >= 12 => "fsr",
            _ => "off",
        };
        overall(
            value,
            &mut out.options,
            "--set display.frame_generation={value}",
        );
        note(
            "Frame generation",
            match value {
                "full" => "DLSS Full",
                "fsr" => "FSR frame generation",
                _ => "Off",
            },
        );
    }
    if has("LARP_FRAME_GENERATOR") && has("LARP_FRAME_GENERATION") {
        let generator = if vendor == "NVIDIA" { "dlss" } else { "fsr" };
        if out.options.contains_key("LARP_FRAME_GENERATION")
            && out.options.get("LARP_FRAME_GENERATION").map(String::as_str) != Some("off")
        {
            overall(generator, &mut out.options, "LARP_FRAME_GENERATOR");
        }
    }
    if has("LARP_FG_BACKEND") && vendor == "NVIDIA" && is_rtx_40_or_50(rig) {
        overall("ngx", &mut out.options, "LARP_FG_BACKEND");
    }
    if has("LARP_DLSS_PRESET") {
        let value = if vram >= 24 || vendor == "NVIDIA" && is_rtx_40_or_50(rig) && vram >= 16 {
            "m"
        } else {
            "k"
        };
        overall(value, &mut out.options, "LARP_DLSS_PRESET");
    }
    if has("LARP_MFG_UNLOCKER") {
        let value = if vendor == "NVIDIA" && is_rtx_30(rig) {
            "1"
        } else if vendor == "NVIDIA" && is_rtx_40_or_50(rig) {
            "auto"
        } else {
            "0"
        };
        overall(value, &mut out.options, "LARP_MFG_UNLOCKER");
    }
    if has("LARP_REFLEX") && vendor == "NVIDIA" {
        overall(
            if is_rtx_40_or_50(rig) { "boost" } else { "on" },
            &mut out.options,
            "LARP_REFLEX",
        );
    }
    // Resolution and frame rate.
    let resolution = if vram > 0 && vram <= 6 {
        "1280x720"
    } else if low_mem {
        "1920x1080"
    } else {
        "2560x1440"
    };
    for key in ["LARP_RESOLUTION", "--set display.output={value}"] {
        if has(key) {
            overall(resolution, &mut out.options, key);
            note(
                "Resolution",
                match resolution {
                    "1280x720" => "1280×720",
                    "1920x1080" => "1920×1080",
                    _ => "2560×1440",
                },
            );
        }
    }
    for key in ["LARP_FRAME_RATE", "MINIXS_FPS", "--fps {value}"] {
        if has(key) {
            let value = if vram > 0 && vram <= 6 { "30" } else { "60" };
            overall(value, &mut out.options, key);
            note(
                "Frame-rate cap",
                if value == "30" { "30 fps" } else { "60 fps" },
            );
        }
    }
    if has("LARP_DISPLAY_MODE") {
        overall("borderless", &mut out.options, "LARP_DISPLAY_MODE");
        note("Display mode", "Borderless");
    }
    if has("LARP_LOD_SCALE_DEFAULT") {
        let value = if low_mem { "0.75" } else { "1.00" };
        overall(value, &mut out.options, "LARP_LOD_SCALE_DEFAULT");
    }
    if has("LARP_PRELOAD_THREADS") {
        let value = if low_mem { "low" } else { "high" };
        overall(value, &mut out.options, "LARP_PRELOAD_THREADS");
    }
    if has("LARP_PREWARM_TIER") {
        let value = if low_mem { "essential" } else { "full" };
        overall(value, &mut out.options, "LARP_PREWARM_TIER");
    }
    if has("LARP_PIPELINE_WAIT_MS") && !low_mem {
        overall("8", &mut out.options, "LARP_PIPELINE_WAIT_MS");
    }
    if has("LARP_KEEP_GRAPHICS_PIPELINES") {
        flag_on(&mut out.options, "LARP_KEEP_GRAPHICS_PIPELINES", ram >= 64);
    }
    if has("LARP_KEEP_LASTING_PIPELINES") {
        flag_on(&mut out.options, "LARP_KEEP_LASTING_PIPELINES", ram > 32);
    }
    if has("LARP_KEEP_DRAWN_PIPELINES") {
        flag_on(&mut out.options, "LARP_KEEP_DRAWN_PIPELINES", true);
    }
    if has("LARP_TEXTURE_DETAIL") && low_mem {
        overall("1 level down", &mut out.options, "LARP_TEXTURE_DETAIL");
    }
    if has("LARP_RT_Q3_PROBES") && low_mem {
        overall("8", &mut out.options, "LARP_RT_Q3_PROBES");
    }
    if has("LARP_RT_EXPERIMENTAL") {
        overall("off", &mut out.options, "LARP_RT_EXPERIMENTAL");
    }
    if has("LARP_RT_ULTRA") {
        overall("off", &mut out.options, "LARP_RT_ULTRA");
    }
    if has("--set display.ray_tracing={value}") {
        overall("off", &mut out.options, "--set display.ray_tracing={value}");
    }
    if has("--precompile {value}") {
        overall("smart", &mut out.options, "--precompile {value}");
        note("Shader precompile", "Smart");
    }
    if has("--fg-type {value}") {
        overall("auto", &mut out.options, "--fg-type {value}");
    }
    if has("LARP_FRAME_PACING") {
        overall("smooth", &mut out.options, "LARP_FRAME_PACING");
    }
    if has("LARP_SKIP_INTRO") {
        flag_on(&mut out.options, "LARP_SKIP_INTRO", true);
    }
    if has("LARP_SKIP_BINK") {
        overall("1", &mut out.options, "LARP_SKIP_BINK");
    }
    if has("LARP_WEATHER_FIX") {
        flag_on(&mut out.options, "LARP_WEATHER_FIX", true);
    }
    if has("LARP_SUBRENDER_WORKERS") {
        overall("auto", &mut out.options, "LARP_SUBRENDER_WORKERS");
    }
    if has("LARP_NO_ADVISOR") {
        flag_on(&mut out.options, "LARP_NO_ADVISOR", true);
    }
    if has("--set display.fullscreen=true") {
        out.options
            .insert("--set display.fullscreen=true".to_owned(), "0".to_owned());
    }
    if has("--set display.vsync=true") {
        out.options
            .insert("--set display.vsync=true".to_owned(), "0".to_owned());
    }
    if has("LARP_HDR") {
        out.options.insert("LARP_HDR".to_owned(), "0".to_owned());
    }
    if has("AMER_STREAM_BUDGET") && low_mem {
        overall(
            if vram <= 6 { "1536" } else { "2048" },
            &mut out.options,
            "AMER_STREAM_BUDGET",
        );
    }
    // VIctory low-memory knobs.
    if has("--set VICTORY_POOL_SMALL={value}") || has("VICTORY_POOL_SMALL") {
        let key = if has("--set VICTORY_POOL_SMALL={value}") {
            "--set VICTORY_POOL_SMALL={value}"
        } else {
            "VICTORY_POOL_SMALL"
        };
        let on = low_mem;
        overall(if on { "1" } else { "0" }, &mut out.options, key);
        if on {
            note("Memory tuning", "Low-memory preset");
        }
    }
    if low_mem {
        for key in [
            "--set VICTORY_BLOCK_ROOM_MB={value}",
            "VICTORY_BLOCK_ROOM_MB",
        ] {
            if has(key) {
                overall(if vram <= 6 { "192" } else { "256" }, &mut out.options, key);
            }
        }
    }
    for key in ["--set VICTORY_TRIM={value}", "VICTORY_TRIM"] {
        if has(key) {
            overall(if low_mem { "1" } else { "0" }, &mut out.options, key);
        }
    }
    if low_mem {
        for key in ["--set VICTORY_TRIM_MB={value}", "VICTORY_TRIM_MB"] {
            if has(key) {
                overall("1200", &mut out.options, key);
            }
        }
    }
    for key in [
        "--set VICTORY_PIPELINE_WAIT_MS={value}",
        "VICTORY_PIPELINE_WAIT_MS",
    ] {
        if has(key) {
            overall(if low_mem { "25" } else { "8" }, &mut out.options, key);
        }
    }
    if low_mem {
        for key in [
            "--set VICTORY_PIPELINE_LOWEST={value}",
            "VICTORY_PIPELINE_LOWEST",
        ] {
            if has(key) {
                overall("0", &mut out.options, key);
            }
        }
    }
    for key in ["--set VICTORY_SLOT_EVICT={value}", "VICTORY_SLOT_EVICT"] {
        if has(key) {
            overall("0", &mut out.options, key);
        }
    }
    for key in [
        "--set VICTORY_PREFETCH_COLD={value}",
        "VICTORY_PREFETCH_COLD",
    ] {
        if has(key) {
            overall("0", &mut out.options, key);
        }
    }
    for key in [
        "--set VICTORY_LEVELS_ON_DEMAND={value}",
        "VICTORY_LEVELS_ON_DEMAND",
    ] {
        if has(key) {
            overall(if low_mem { "auto" } else { "0" }, &mut out.options, key);
        }
    }
    if has("VICTORY_MNK") {
        flag_on(&mut out.options, "VICTORY_MNK", true);
    }
    if has("VICTORY_KEEP_AWAKE") {
        flag_on(&mut out.options, "VICTORY_KEEP_AWAKE", true);
    }
    // Larpcity / CNF and LARP defaults worth keeping on.
    for key in [
        "LARP_FG_HUDLESS",
        "LARP_FG_PACE_MADE",
        "LARP_FAST_HEAP_TABLES",
        "LARP_OPT_COPY_BATCH",
        "LARP_OPT_VIEW_MIRROR",
        "LARP_OPT_LIST_REUSE",
        "LARP_OPT_RELEASE_HELD",
        "LARP_STREAMLINE_VERIFY",
        "LARP_REFLEX_SLEEP",
    ] {
        if has(key) {
            flag_on(&mut out.options, key, true);
        }
    }
    let _ = &mut note;
    let _ = flag_of;
    // The suggestions above use the common names; drop those this port does not know.
    for flag in &recipe.flags {
        let value_key = format!("{}:value", flag.key.trim());
        if let (Some(own), Some(value)) = (own_choices(flag), out.options.get(&value_key))
            && !own.iter().any(|choice| choice.value == *value)
        {
            out.options.remove(&value_key);
            out.options.remove(flag.key.trim());
        }
    }
    out
}

/// Human-readable label for the selected value of a flag.
pub fn choice_label(flag: &FlagSpec, value: &str) -> String {
    if let Some(choices) = choices_for(flag)
        && let Some(choice) = choices.into_iter().find(|choice| choice.value == value)
    {
        return choice.label.into_owned();
    }
    if value.trim().is_empty() {
        flag.label.clone()
    } else {
        value.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use vl_core::recipe::FlagSpec;

    fn flag(key: &str, kind: &str, value: Value) -> FlagSpec {
        FlagSpec {
            key: key.to_owned(),
            kind: kind.to_owned(),
            value,
            ..FlagSpec::default()
        }
    }

    #[test]
    fn top_port_choices_are_curated() {
        assert!(
            catalog_for("LARP_UPSCALER")
                .unwrap()
                .iter()
                .any(|c| c.value == "dlss")
        );
        assert!(
            catalog_for("LARP_FRAME_RATE")
                .unwrap()
                .iter()
                .any(|c| c.value == "60")
        );
        assert!(
            catalog_for("--res {value}")
                .unwrap()
                .iter()
                .any(|c| c.value == "1080to1440")
        );
        assert!(catalog_for("VODKA_PROFILE").is_some());
        assert!(catalog_for("unknown_flag").is_none());
    }

    #[test]
    fn a_ports_own_choices_win_over_the_shared_ones() {
        let mut pacing = flag("LARP_FRAME_PACING", "Env", json!("off"));
        pacing
            .extra
            .insert("choices".to_owned(), json!(["on|On", "off|Off"]));
        assert_eq!(choices_for(&pacing).unwrap()[1].value, "off");
        assert_eq!(choice_label(&pacing, "off"), "Off");
        assert!(!is_toggle(&pacing));
        // "smooth" is the shared suggestion, which this port does not know.
        let recipe = Recipe {
            flags: vec![pacing],
            ..Recipe::default()
        };
        assert!(recommended_for(&recipe, &Rig::default()).options.is_empty());
    }

    #[test]
    fn recommendation_adapts_to_nvidia_and_amd_hardware() {
        let recipe = Recipe {
            flags: vec![
                flag("LARP_UPSCALER", "Env", json!("dlss")),
                flag("LARP_UPSCALER_SCALE", "Env", json!("quality")),
                flag("LARP_FRAME_GENERATION", "Env", json!("2x")),
                flag("LARP_RESOLUTION", "Env", json!("2560x1440")),
                flag("LARP_FRAME_RATE", "Env", json!("60")),
                flag("--console", "Value", json!("series-x")),
            ],
            ..Recipe::default()
        };
        let nvidia = Rig {
            gpu_name: "NVIDIA GeForce RTX 4070".to_owned(),
            gpu_vendor: "NVIDIA".to_owned(),
            vram_gb: 12,
            ram_gb: 32,
        };
        let rec = recommended_for(&recipe, &nvidia);
        assert_eq!(
            rec.options.get("LARP_UPSCALER:value").map(String::as_str),
            Some("dlss")
        );
        assert_eq!(
            rec.options
                .get("LARP_FRAME_GENERATION:value")
                .map(String::as_str),
            Some("2x")
        );
        assert_eq!(
            rec.options.get("LARP_RESOLUTION:value").map(String::as_str),
            Some("2560x1440")
        );
        assert_eq!(
            rec.options.get("LARP_FRAME_RATE:value").map(String::as_str),
            Some("60")
        );
        assert_eq!(
            rec.options.get("--console:value").map(String::as_str),
            Some("series-s")
        );

        let amd = Rig {
            gpu_name: "AMD Radeon RX 6600".to_owned(),
            gpu_vendor: "AMD".to_owned(),
            vram_gb: 8,
            ram_gb: 16,
        };
        let rec = recommended_for(&recipe, &amd);
        assert_eq!(
            rec.options.get("LARP_UPSCALER:value").map(String::as_str),
            Some("fsr")
        );
        assert_eq!(
            rec.options
                .get("LARP_UPSCALER_SCALE:value")
                .map(String::as_str),
            Some("balanced")
        );
        assert_eq!(
            rec.options.get("LARP_RESOLUTION:value").map(String::as_str),
            Some("1920x1080")
        );
        assert!(!rec.options.contains_key("LARP_FRAME_GENERATION"));
    }

    #[test]
    fn catalog_tokens_match_top_ports() {
        let rt = catalog_for("--set display.ray_tracing={value}").unwrap();
        assert_eq!(
            rt.iter().map(|c| &*c.value).collect::<Vec<_>>(),
            vec!["off", "on", "custom"]
        );
        let up = catalog_for("LARP_UPSCALER").unwrap();
        assert!(up.iter().any(|c| c.value == "dlss-rr"));
        assert!(up.iter().any(|c| c.value == "dittosr"));
        assert!(!up.iter().any(|c| c.value == "fsr4"));
        assert!(
            catalog_for("--set display.output={value}")
                .unwrap()
                .iter()
                .any(|c| c.value == "monitor")
        );
        assert!(
            catalog_for("DARNER_PROMPTS")
                .unwrap()
                .iter()
                .any(|c| c.value == "keyboard")
        );
        assert!(
            catalog_for("LARP_TEXTURE_DETAIL")
                .unwrap()
                .iter()
                .any(|c| c.value == "1 level down")
        );
    }

    #[test]
    fn path_env_flags_are_not_toggles() {
        let home = FlagSpec {
            key: "DARNER_HOME".to_owned(),
            kind: "Env".to_owned(),
            label: "Settings folder".to_owned(),
            desc: "Where settings go".to_owned(),
            ..FlagSpec::default()
        };
        assert!(!is_toggle(&home));
        let mnk = flag("VICTORY_MNK", "Env", Value::Null);
        assert!(is_toggle(&mnk));
        let cnf = FlagSpec {
            key: "CNF_AMD_PROFILE".to_owned(),
            kind: "Env".to_owned(),
            value: json!("x"),
            default: json!("x"),
            off_value: json!("s"),
            ..FlagSpec::default()
        };
        assert!(!is_toggle(&cnf));
        assert!(choices_for(&cnf).is_some());
    }

    #[test]
    fn pengvin_recommendation_uses_pengvin_tokens() {
        let value_flag = |key: &str, value: &str, default: &str| FlagSpec {
            key: key.to_owned(),
            kind: "Value".to_owned(),
            value: json!(value),
            default: json!(default),
            ..FlagSpec::default()
        };
        let recipe = Recipe {
            flags: vec![
                value_flag("--set title.console={value}", "series-s", "series-s"),
                value_flag("--set display.output={value}", "2560x1440", "2560x1440"),
                value_flag("--set display.upscaler={value}", "fsr4", "fsr4"),
                value_flag("--set display.frame_generation={value}", "fsr", "fsr"),
                value_flag("--set display.ray_tracing={value}", "off", "off"),
                value_flag("--precompile {value}", "smart", "smart"),
            ],
            ..Recipe::default()
        };
        let rig = Rig {
            gpu_name: "NVIDIA GeForce RTX 4070 SUPER".to_owned(),
            gpu_vendor: "NVIDIA".to_owned(),
            vram_gb: 12,
            ram_gb: 32,
        };
        let rec = recommended_for(&recipe, &rig);
        assert_eq!(
            rec.options
                .get("--set display.upscaler={value}:value")
                .map(String::as_str),
            Some("dlss")
        );
        assert_eq!(
            rec.options
                .get("--set display.frame_generation={value}:value")
                .map(String::as_str),
            Some("full")
        );
        assert_eq!(
            rec.options
                .get("--set title.console={value}:value")
                .map(String::as_str),
            Some("series-s")
        );
        assert_eq!(
            rec.options
                .get("--set display.ray_tracing={value}:value")
                .map(String::as_str),
            Some("off")
        );
        assert_eq!(
            rec.options
                .get("--precompile {value}:value")
                .map(String::as_str),
            Some("smart")
        );
    }

    #[test]
    fn low_memory_recommendation_uses_tiered_tokens() {
        let recipe = Recipe {
            flags: vec![
                FlagSpec {
                    key: "--set VICTORY_LEVELS_ON_DEMAND={value}".to_owned(),
                    kind: "Value".to_owned(),
                    value: json!("1"),
                    default: json!("auto"),
                    ..FlagSpec::default()
                },
                FlagSpec {
                    key: "--set VICTORY_POOL_SMALL={value}".to_owned(),
                    kind: "Value".to_owned(),
                    value: json!("1"),
                    default: json!("0"),
                    ..FlagSpec::default()
                },
                FlagSpec {
                    key: "LARP_TEXTURE_DETAIL".to_owned(),
                    kind: "Env".to_owned(),
                    value: json!("full"),
                    ..FlagSpec::default()
                },
                FlagSpec {
                    key: "LARP_RESOLUTION".to_owned(),
                    kind: "Env".to_owned(),
                    value: json!("2560x1440"),
                    ..FlagSpec::default()
                },
                FlagSpec {
                    key: "LARP_FRAME_RATE".to_owned(),
                    kind: "Env".to_owned(),
                    value: json!("60"),
                    ..FlagSpec::default()
                },
            ],
            ..Recipe::default()
        };
        let rig = Rig {
            gpu_name: "NVIDIA GeForce RTX 2060".to_owned(),
            gpu_vendor: "NVIDIA".to_owned(),
            vram_gb: 6,
            ram_gb: 16,
        };
        let rec = recommended_for(&recipe, &rig);
        assert_eq!(
            rec.options.get("LARP_RESOLUTION:value").map(String::as_str),
            Some("1280x720")
        );
        assert_eq!(
            rec.options.get("LARP_FRAME_RATE:value").map(String::as_str),
            Some("30")
        );
        assert_eq!(
            rec.options
                .get("LARP_TEXTURE_DETAIL:value")
                .map(String::as_str),
            Some("1 level down")
        );
        assert_eq!(
            rec.options
                .get("--set VICTORY_POOL_SMALL={value}:value")
                .map(String::as_str),
            Some("1")
        );
        assert_eq!(
            rec.options
                .get("--set VICTORY_LEVELS_ON_DEMAND={value}:value")
                .map(String::as_str),
            Some("auto")
        );
    }

    #[test]
    fn resolve_state_defaults_env_flags_with_value_on() {
        let mut env = flag("CNF_PROFILE", "Env", json!("x"));
        env.default = json!("x");
        let (checked, value) = resolve_state(&env, &Map::new());
        assert!(checked);
        assert_eq!(value.as_deref(), Some("x"));
        let mut options = Map::new();
        options.insert("CNF_PROFILE".to_owned(), Value::String("0".to_owned()));
        assert!(!resolve_state(&env, &options).0);
    }

    #[test]
    fn toggles_are_detected_for_switch_and_env_flags() {
        let switch = flag("--preload", "Switch", Value::Null);
        assert!(is_toggle(&switch));
        let env_on = flag("LARP_HDR", "Env", json!("1"));
        assert!(is_toggle(&env_on));
        let env_choice = flag("LARP_UPSCALER", "Env", json!("dlss"));
        assert!(!is_toggle(&env_choice));
        let env_empty = flag("VICTORY_MNK", "Env", Value::Null);
        assert!(is_toggle(&env_empty));
        assert!(choices_for(&env_empty).is_none());
    }
}
