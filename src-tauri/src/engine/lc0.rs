//! lc0-specific setup: which options to send for each kind of opponent.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::catalog::{OpponentKind, OpponentLevel};
use super::platform::CPU_BACKEND;
use super::process::Engine;
use crate::error::{Error, Result};
use crate::settings::Settings;

/// Loading a network onto a slow GPU can take a while the first time.
pub const READY_TIMEOUT: Duration = Duration::from_secs(180);

/// Maia's opening variety: sample its moves at this temperature, falling to
/// none over this many moves, so games differ without weakening the rest.
const OPENING_VARIETY: (f64, u32) = (1.0, 10);

/// Options sent to lc0 before a game or analysis.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lc0Config {
    pub weights: PathBuf,
    pub backend: Option<String>,
    pub backend_opts: Option<String>,
    pub threads: Option<u32>,
    pub minibatch_size: Option<u32>,
    pub max_prefetch: Option<u32>,
    pub smart_pruning_factor: Option<f64>,
    pub temperature: Option<f64>,
    pub temp_decay_moves: Option<u32>,
    pub multipv: Option<u32>,
}

impl Lc0Config {
    /// Full strength with the user's backend choice (analysis, hints, full opponent).
    pub fn full(weights: PathBuf, settings: &Settings) -> Self {
        Lc0Config {
            weights,
            backend: settings.backend.clone(),
            backend_opts: settings.backend_opts.clone(),
            threads: settings.threads,
            ..Default::default()
        }
    }

    /// Settings for a training opponent.
    pub fn for_level(level: &OpponentLevel, weights: PathBuf, settings: &Settings) -> Self {
        match level.kind {
            OpponentKind::Maia => {
                // A temperature of the level's own is part of its strength;
                // otherwise "variety" samples Maia's moves in the opening only.
                let (temperature, temp_decay_moves) = if level.temperature > 0.0 {
                    (Some(level.temperature), Some(level.temp_decay_moves))
                } else if settings.opponent_variety {
                    (Some(OPENING_VARIETY.0), Some(OPENING_VARIETY.1))
                } else {
                    (None, None)
                };
                Lc0Config {
                    weights,
                    // A few nodes per move: the CPU is instant and avoids GPU start-up cost.
                    backend: Some(CPU_BACKEND.into()),
                    threads: Some(1),
                    minibatch_size: Some(1),
                    max_prefetch: Some(0),
                    // Exact node counts, as for Leela, when a level searches.
                    smart_pruning_factor: (level.nodes.unwrap_or(1) > 1).then_some(0.0),
                    temperature,
                    temp_decay_moves,
                    ..Default::default()
                }
            }
            OpponentKind::Leela => {
                // Up to 16 nodes the CPU answers instantly; GPU start-up would only add delay.
                let small = level.nodes.unwrap_or(1) <= 16;
                Lc0Config {
                    weights,
                    backend: if small { Some(CPU_BACKEND.into()) } else { settings.backend.clone() },
                    backend_opts: if small { None } else { settings.backend_opts.clone() },
                    threads: if small { Some(1) } else { settings.threads },
                    minibatch_size: small.then_some(1),
                    max_prefetch: small.then_some(0),
                    // Exact node counts make each level play at a consistent strength.
                    smart_pruning_factor: Some(0.0),
                    temperature: Some(level.temperature),
                    temp_decay_moves: Some(level.temp_decay_moves),
                    ..Default::default()
                }
            }
            OpponentKind::Full => Lc0Config::full(weights, settings),
        }
    }

    /// The `setoption` commands, in order. Hidden lc0 options (Temperature and
    /// friends) are accepted even though `uci` doesn't list them.
    pub fn commands(&self) -> Vec<(String, String)> {
        let mut out = vec![("WeightsFile".to_string(), self.weights.to_string_lossy().into_owned()), ("UCI_ShowWDL".into(), "true".into())];
        if let Some(b) = &self.backend {
            out.push(("Backend".into(), b.clone()));
        }
        if let Some(o) = &self.backend_opts {
            out.push(("BackendOptions".into(), o.clone()));
        }
        if let Some(t) = self.threads {
            out.push(("Threads".into(), t.to_string()));
        }
        if let Some(m) = self.minibatch_size {
            out.push(("MinibatchSize".into(), m.to_string()));
        }
        if let Some(p) = self.max_prefetch {
            out.push(("MaxPrefetch".into(), p.to_string()));
        }
        if let Some(s) = self.smart_pruning_factor {
            out.push(("SmartPruningFactor".into(), s.to_string()));
        }
        if let Some(t) = self.temperature {
            out.push(("Temperature".into(), t.to_string()));
        }
        if let Some(d) = self.temp_decay_moves {
            out.push(("TempDecayMoves".into(), d.to_string()));
        }
        if let Some(m) = self.multipv {
            out.push(("MultiPV".into(), m.to_string()));
        }
        out
    }
}

/// Start lc0 (or any UCI engine standing in for it), apply the config and wait
/// until the network is loaded.
pub async fn start(path: &Path, config: &Lc0Config) -> Result<Arc<Engine>> {
    if !config.weights.exists() {
        return Err(Error::NotFound(format!("network file missing: {}", config.weights.display())));
    }
    super::launch(path, &config.commands()).await
}

/// Backend lc0 reports on stderr, e.g. "metal (AMD Radeon Pro 560X)". Not
/// every backend prints this banner (the ONNX ones don't).
pub fn backend_in_use(engine: &Engine) -> Option<String> {
    engine.stderr_lines().iter().rev().find_map(|line| parse_backend_line(line))
}

fn parse_backend_line(line: &str) -> Option<String> {
    let rest = line.split("Initialized ").nth(1)?;
    let (backend, device) = rest.split_once(" backend")?;
    let device = device.split("on device ").nth(1).map(str::trim);
    Some(match device {
        Some(d) if !d.is_empty() => format!("{backend} ({d})"),
        _ => backend.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::catalog::{Catalog, OpponentLevel};
    use crate::engine::platform::GPU_BACKEND;

    fn option(cfg: &Lc0Config, name: &str) -> Option<String> {
        cfg.commands().into_iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    #[test]
    fn maia_runs_on_the_cpu() {
        let c = Catalog::load();
        for id in ["maia-1100", "maia-1700", "maia-2200"] {
            let cfg = Lc0Config::for_level(c.level(id).unwrap(), "/n/m.pb.gz".into(), &Settings::default());
            assert_eq!(option(&cfg, "Backend").as_deref(), Some(CPU_BACKEND), "{id}");
            assert_eq!(option(&cfg, "MinibatchSize").as_deref(), Some("1"), "{id}");
            assert_eq!(option(&cfg, "UCI_ShowWDL").as_deref(), Some("true"), "{id}");
        }
    }

    #[test]
    fn maia_variety_only_touches_levels_without_their_own_temperature() {
        let c = Catalog::load();
        let no_variety = Settings { opponent_variety: false, ..Settings::default() };
        // Maia's own strength: varied openings, or none at all.
        let own = c.level("maia-1700").unwrap();
        let cfg = Lc0Config::for_level(own, "/n/m.pb.gz".into(), &Settings::default());
        assert_eq!((option(&cfg, "Temperature").as_deref(), option(&cfg, "TempDecayMoves").as_deref()), (Some("1"), Some("10")));
        assert_eq!(option(&Lc0Config::for_level(own, "/n/m.pb.gz".into(), &no_variety), "Temperature"), None);
        // A weakened level keeps its constant temperature either way.
        let weak = c.level("maia-1100").unwrap();
        for settings in [Settings::default(), no_variety] {
            let cfg = Lc0Config::for_level(weak, "/n/m.pb.gz".into(), &settings);
            assert_eq!(option(&cfg, "Temperature").as_deref(), Some(weak.temperature.to_string().as_str()));
            assert_eq!(option(&cfg, "TempDecayMoves").as_deref(), Some("0"));
        }
    }

    #[test]
    fn strong_maia_levels_search_exactly() {
        let c = Catalog::load();
        let strong = c.level("maia-2200").unwrap();
        assert!(strong.nodes.unwrap() > 1);
        let cfg = Lc0Config::for_level(strong, "/n/m.pb.gz".into(), &Settings::default());
        assert_eq!(cfg.smart_pruning_factor, Some(0.0));
        // One-node levels don't need it.
        let cfg = Lc0Config::for_level(c.level("maia-1700").unwrap(), "/n/m.pb.gz".into(), &Settings::default());
        assert_eq!(cfg.smart_pruning_factor, None);
    }

    #[test]
    fn deep_searching_levels_use_the_users_backend() {
        let c = Catalog::load();
        let s = Settings { backend: Some(GPU_BACKEND.into()), backend_opts: Some("gpu=1".into()), ..Settings::default() };
        // More than 16 nodes per move: worth the GPU.
        let deep = OpponentLevel { nodes: Some(64), ..c.level("leela-8").unwrap().clone() };
        let cfg = Lc0Config::for_level(&deep, "/n/x".into(), &s);
        assert_eq!(cfg.backend.as_deref(), Some(GPU_BACKEND));
        assert_eq!(cfg.backend_opts.as_deref(), Some("gpu=1"));
        assert_eq!(cfg.smart_pruning_factor, Some(0.0));
        // Shallow levels answer instantly on the CPU.
        for id in ["leela-1", "leela-8"] {
            let cfg = Lc0Config::for_level(c.level(id).unwrap(), "/n/x".into(), &s);
            assert_eq!(cfg.backend.as_deref(), Some(CPU_BACKEND), "{id}");
        }
    }

    #[test]
    fn parses_backend_banner() {
        assert_eq!(
            parse_backend_line("Initialized metal backend on device AMD Radeon Pro 560X").as_deref(),
            Some("metal (AMD Radeon Pro 560X)")
        );
        assert_eq!(parse_backend_line("Initialized blas backend").as_deref(), Some("blas"));
        assert_eq!(parse_backend_line("Loading weights file from: x"), None);
    }
}
