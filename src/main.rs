mod aug;
mod chart;
mod cli;
mod data;
mod expr;

use std::fs::File;
use std::io::{self, Read};

use anyhow::{Context, Result};
use clap::Parser;

use crate::cli::{Cli, Command, PlotArgs, preprocess_args};
use crate::data::{Dataset, read_dataset};

fn main() {
    let cli = Cli::parse_from(preprocess_args(std::env::args()));

    if let Err(error) = run(cli) {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Plot(args) => plot(args),
        Command::Aug(args) => aug::run(&args),
    }
}

fn plot(args: PlotArgs) -> Result<()> {
    let mut reader: Box<dyn Read> = match &args.file {
        Some(path) => Box::new(
            File::open(path).with_context(|| format!("could not open {}", path.display()))?,
        ),
        None => Box::new(io::stdin()),
    };

    let data = read_dataset(&mut reader, &args.x, &args.y, &args.yright)?;

    if data.skipped_rows > 0 {
        eprintln!(
            "warning: skipped {} row(s) with no usable values",
            data.skipped_rows
        );
    }

    if data.invalid_values > 0 {
        eprintln!(
            "warning: ignored {} non-numeric value(s)",
            data.invalid_values
        );
    }

    for series in data.series() {
        if series.values.iter().all(Option::is_none) {
            eprintln!(
                "warning: column {:?} has no numeric values and will not be drawn",
                series.label
            );
        }
    }

    let title = args
        .title
        .clone()
        .unwrap_or_else(|| default_title(&args, &data));

    chart::run(data, title, args.width, args.height)
}

fn default_title(args: &PlotArgs, data: &Dataset) -> String {
    let source = args
        .file
        .as_ref()
        .and_then(|path| path.file_name())
        .and_then(|name| name.to_str())
        .unwrap_or("CSV");

    let series = data
        .series()
        .map(|series| series.label.as_str())
        .collect::<Vec<_>>()
        .join(", ");

    if series.is_empty() {
        format!("{source}  ·  {}", data.x_label)
    } else {
        format!("{source}  ·  {} vs {series}", data.x_label)
    }
}
