mod adapter;
mod audit;
mod validation;

use std::{
    env,
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use grimoria_compendium::ValidationError;
use serde::Serialize;
use serde_json::{Value, json};

use adapter::error;

type Diagnostics = Vec<ValidationError>;
const MAX_JSON_BYTES: usize = 64 * 1024 * 1024;
const USAGE: &str = "grimoria-compendium convert <synthetic-source.json> <pack.json> [dependencies.json]
grimoria-compendium adapt canonical <adapter-output.json> <pack.json> [dependencies.json]
grimoria-compendium validate <pack.json|pack.zip> [dependencies.json]
grimoria-compendium audit <inventory.json> <pack.json|pack.zip|-> <report.json> [dependencies.json]";

fn main() -> ExitCode {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    match run(&args) {
        Ok(code) => code,
        Err(diagnostics) => {
            eprintln!(
                "{}",
                json!({ "status": "error", "diagnostics": diagnostics })
            );
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[PathBuf]) -> Result<ExitCode, Diagnostics> {
    let (action, paths) = args.split_first().map_or(("", &[][..]), |(action, paths)| {
        (action.to_str().unwrap_or_default(), paths)
    });
    match (action, paths) {
        ("--help" | "-h" | "help", []) => println!("{USAGE}"),
        ("convert", [source, output, rest @ ..]) if rest.len() <= 1 => {
            convert(source, output, rest.first().map(PathBuf::as_path), true)?;
        }
        ("adapt", [format, source, output, rest @ ..])
            if format == Path::new("canonical") && rest.len() <= 1 =>
        {
            convert(source, output, rest.first().map(PathBuf::as_path), false)?;
        }
        ("validate", [path, rest @ ..]) if rest.len() <= 1 => {
            let pack = validation::load_pack(path)?;
            let available = validation::load_dependencies(rest.first().map(PathBuf::as_path))?;
            require_valid(validation::validate(&pack, &available))?;
        }
        ("audit", [inventory, pack, report, rest @ ..]) if rest.len() <= 1 => {
            return audit(inventory, pack, report, rest.first().map(PathBuf::as_path));
        }
        _ => return Err(vec![error("", "usage", USAGE)]),
    }
    Ok(ExitCode::SUCCESS)
}

fn convert(
    source: &Path,
    output: &Path,
    dependencies: Option<&Path>,
    synthetic: bool,
) -> Result<(), Diagnostics> {
    distinct_output(output, [Some(source), dependencies])?;
    let value = read_json(source)?;
    let value = if synthetic {
        adapter::convert_synthetic(value)?
    } else {
        value
    };
    let locate = |diagnostics: Diagnostics| {
        if synthetic {
            diagnostics
                .into_iter()
                .map(adapter::source_diagnostic)
                .collect()
        } else {
            diagnostics
        }
    };
    let pack = validation::parse_json_pack(&value).map_err(locate)?;
    let available = validation::load_dependencies(dependencies)?;
    require_valid(validation::validate(&pack, &available)).map_err(locate)?;
    write_json(output, &value)
}

fn audit(
    inventory_path: &Path,
    pack_path: &Path,
    report_path: &Path,
    dependencies: Option<&Path>,
) -> Result<ExitCode, Diagnostics> {
    distinct_output(
        report_path,
        [Some(inventory_path), Some(pack_path), dependencies],
    )?;
    let inventory = audit::Inventory::load(inventory_path)?;
    let mut diagnostics = Vec::new();
    let pack = if !inventory.available() {
        None
    } else if pack_path == Path::new("-") {
        diagnostics.push(error("", "missing_pack", "No converted pack was provided"));
        None
    } else {
        match validation::load_pack(pack_path) {
            Ok(pack) => {
                match validation::load_dependencies(dependencies) {
                    Ok(available) => diagnostics = validation::validate(&pack, &available),
                    Err(issues) => diagnostics = issues,
                }
                Some(pack)
            }
            Err(issues) => {
                diagnostics = issues;
                None
            }
        }
    };
    let report = inventory.compare(pack.as_ref(), diagnostics);
    write_json(report_path, &report)?;
    Ok(if report.is_complete() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    })
}

fn require_valid(diagnostics: Diagnostics) -> Result<(), Diagnostics> {
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

fn distinct_output<const N: usize>(
    output: &Path,
    inputs: [Option<&Path>; N],
) -> Result<(), Diagnostics> {
    if let Ok(existing) = output.canonicalize()
        && inputs
            .into_iter()
            .flatten()
            .filter_map(|path| path.canonicalize().ok())
            .any(|path| path == existing)
    {
        return Err(vec![error(
            "",
            "output_matches_input",
            "Output must use a different file than the inputs",
        )]);
    }
    Ok(())
}

fn read_file(path: &Path, limit: usize) -> Result<Vec<u8>, Diagnostics> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take((limit + 1) as u64).read_to_end(&mut bytes))
        .map_err(|issue| file_error(path, issue))?;
    if bytes.len() > limit {
        return Err(vec![error(
            "",
            "input_too_large",
            format!("{} exceeds {limit} bytes", path.display()),
        )]);
    }
    Ok(bytes)
}

fn read_json(path: &Path) -> Result<Value, Diagnostics> {
    let bytes = read_file(path, MAX_JSON_BYTES)?;
    serde_json::from_slice(&bytes).map_err(|issue| {
        vec![error(
            "",
            "invalid_json",
            format!("{}: {issue}", path.display()),
        )]
    })
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), Diagnostics> {
    let directory = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file =
        tempfile::NamedTempFile::new_in(directory).map_err(|issue| file_error(path, issue))?;
    serde_json::to_writer(&mut file, value).map_err(|issue| file_error(path, issue))?;
    file.write_all(b"\n")
        .map_err(|issue| file_error(path, issue))?;
    file.persist(path)
        .map_err(|issue| file_error(path, issue.error))?;
    Ok(())
}

fn file_error(path: &Path, issue: impl std::fmt::Display) -> Diagnostics {
    vec![error(
        "",
        "io_error",
        format!("{}: {issue}", path.display()),
    )]
}
