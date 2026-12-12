//! `zydra-recipe-check [--max-entry-bytes N] FILE`: loads a built catalog
//! (`recipes.json`) with [`Catalog::from_json`], the same load the front door
//! and the guest make, so it refuses whatever they would. With
//! `--max-entry-bytes`, it also refuses any recipe whose compact JSON is
//! longer than N bytes (the rolling sync keeps each entry under the guest's
//! recipe input limit). Prints `ok <count> recipes sha256 <hex of FILE>` and
//! exits 0; otherwise prints the error and exits 1.

use std::process::ExitCode;

use zydra_recipe::{Catalog, sha256_hex};

const USAGE: &str = "usage: zydra-recipe-check [--max-entry-bytes N] FILE";

fn check(args: &[String]) -> Result<String, String> {
    let (max, file) = match args {
        [file] if !file.starts_with('-') => (None, file),
        [flag, max, file] if flag == "--max-entry-bytes" && !file.starts_with('-') => {
            let max: usize = max.parse().map_err(|_| format!("--max-entry-bytes {max} is not a number of bytes"))?;
            (Some(max), file)
        }
        _ => return Err(USAGE.to_owned()),
    };
    let bytes = std::fs::read(file).map_err(|error| format!("reading {file}: {error}"))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| format!("{file} is not UTF-8"))?;
    let catalog = Catalog::from_json(text).map_err(|error| format!("{file}: {error}"))?;
    if let Some(max) = max {
        for recipe in &catalog.recipes {
            let size = serde_json::to_vec(recipe).expect("a recipe always serializes").len();
            if size > max {
                return Err(format!("{file}: recipe {} is {size} bytes as JSON, more than {max}", recipe.id));
            }
        }
    }
    Ok(format!("ok {} recipes sha256 {}", catalog.recipes.len(), sha256_hex(&bytes)))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match check(&args) {
        Ok(line) => {
            println!("{line}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("zydra-recipe-check: {error}");
            ExitCode::FAILURE
        }
    }
}
