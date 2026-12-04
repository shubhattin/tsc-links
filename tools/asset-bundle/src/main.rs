//! `asset-bundle <binary> <out-dir> [cache-dir]`
//!
//! Scans `<binary>` for Topcoat `asset!` declarations and writes the hashed
//! files plus `manifest.toml` into `<out-dir>`. Remote assets are downloaded
//! into `cache-dir` (default `target/topcoat/cache/assets`, as the CLI does).

use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
  let mut args = std::env::args_os().skip(1);
  let (Some(binary), Some(out_dir)) = (args.next(), args.next()) else {
    eprintln!("usage: asset-bundle <binary> <out-dir> [cache-dir]");
    return ExitCode::from(2);
  };
  let cache_dir = args.next().map_or_else(
    || PathBuf::from("target/topcoat/cache/assets"),
    PathBuf::from,
  );

  let bytes = match std::fs::read(&binary) {
    Ok(bytes) => bytes,
    Err(e) => {
      eprintln!("cannot read {}: {e}", PathBuf::from(&binary).display());
      return ExitCode::FAILURE;
    }
  };
  let config = topcoat_asset::BundlerConfig::new().cache_dir(cache_dir);
  match topcoat_asset::Bundler::new(&config).bundle(&bytes, &out_dir) {
    Ok(()) => {
      eprintln!("bundled assets into {}", PathBuf::from(&out_dir).display());
      ExitCode::SUCCESS
    }
    Err(e) => {
      eprintln!("asset bundling failed: {e}");
      ExitCode::FAILURE
    }
  }
}
