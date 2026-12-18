mod extract;
mod geom;
mod layout;
mod matching;
mod serve;

use anyhow::{bail, Result};
use std::path::PathBuf;

fn arg<T: std::str::FromStr>(args: &[String], name: &str, default: T) -> T {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

const USAGE: &str = "\
poppygrid <command> [options]

  extract   photos -> per-card ink masks         --raw raw  --data data  --width 512
  match     chains + grids from masks            --data data
              --alpha 6        reward per stroke crossing a seam (cost = unmatched_bins - alpha*crossings)
              --min-cross 2    min strokes crossing each seam (rejects empty-empty seams)
              --k 48           neighbours kept per piece side
              --beam 30000     beam width
              --top 40         results kept per group
              --crop-step 16   px between square-crop offsets
              --tol 3          positional tolerance in bins (256 bins per edge)
              --max-chain 5
  serve     local viewer                          --data data  --port 8080
  all       extract + match
";

fn match_params(args: &[String]) -> matching::Params {
    let d = matching::Params::default();
    matching::Params {
        alpha: arg(args, "--alpha", d.alpha),
        min_cross: arg(args, "--min-cross", d.min_cross),
        k: arg(args, "--k", d.k),
        per_card: arg(args, "--per-card", d.per_card),
        beam: arg(args, "--beam", d.beam),
        top: arg(args, "--top", d.top),
        crop_step: arg(args, "--crop-step", d.crop_step),
        band: arg(args, "--band", d.band),
        tol: arg(args, "--tol", d.tol),
        max_chain: arg(args, "--max-chain", d.max_chain),
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("help");
    let data: PathBuf = arg(&args, "--data", PathBuf::from("data"));
    let raw: PathBuf = arg(&args, "--raw", PathBuf::from("raw"));
    match cmd {
        "extract" => extract::run(&raw, &data, arg(&args, "--width", 512usize)),
        "match" => matching::run(&data, &match_params(&args)),
        "all" => {
            extract::run(&raw, &data, arg(&args, "--width", 512usize))?;
            matching::run(&data, &match_params(&args))
        }
        "serve" => serve::run(&data, arg(&args, "--port", 8080u16)),
        _ => {
            eprint!("{USAGE}");
            if cmd == "help" || cmd == "--help" { Ok(()) } else { bail!("unknown command {cmd}") }
        }
    }
}
