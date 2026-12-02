use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

/// A command-line data toolkit.
#[derive(Debug, Parser)]
#[command(
    name = "bianfu",
    version,
    about = "A command-line data plotting toolkit",
    long_about = "Bianfu (蝙蝠) is a command-line data toolkit. `plot` renders CSV data as a line chart in a native GPUI window; `aug` adds a computed column to a CSV file.",
    propagate_version = true,
    subcommand_required = true,
    arg_required_else_help = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Plot CSV data as a line chart.
    Plot(PlotArgs),

    /// Add a computed column to a CSV file.
    Aug(AugArgs),
}

#[derive(Debug, Args)]
#[command(
    after_help = "Examples:\n  bianfu plot --file data.csv -x date -y revenue:cost\n  bianfu plot --file data.csv -x date -y '$<Cumsum(revenue)>:revenue'\n  cat data.csv | bianfu plot -x date -y revenue -yright temperature\n\n-yright is accepted as an alias for --yright."
)]
pub struct PlotArgs {
    /// CSV file to read. Reads standard input when omitted.
    #[arg(short, long, value_name = "FILE")]
    pub file: Option<PathBuf>,

    /// Column or $<...> expression to use as the x axis.
    #[arg(short = 'x', long = "x", value_name = "COLUMN|EXPR")]
    pub x: String,

    /// Column(s) or $<...> expressions for the left y axis, separated by colons.
    #[arg(
        short = 'y',
        long = "y",
        value_name = "COLUMN|EXPR[:COLUMN|EXPR...]",
        value_delimiter = ':',
        required = true
    )]
    pub y: Vec<String>,

    /// Column(s) or $<...> expressions for the right y axis, separated by colons.
    #[arg(
        long = "yright",
        value_name = "COLUMN|EXPR[:COLUMN|EXPR...]",
        value_delimiter = ':'
    )]
    pub yright: Vec<String>,

    /// Chart title. Defaults to the file name and plotted columns.
    #[arg(long, value_name = "TEXT")]
    pub title: Option<String>,

    /// Initial window width in pixels.
    #[arg(long, default_value_t = 1180.0, value_name = "PIXELS")]
    pub width: f32,

    /// Initial window height in pixels.
    #[arg(long, default_value_t = 720.0, value_name = "PIXELS")]
    pub height: f32,
}

#[derive(Debug, Args)]
#[command(
    after_help = "Examples:\n  bianfu aug -f data.csv --pos 2 --expr '$<Cumsum(revenue)>'\n  bianfu aug -f data.csv --pos 2 --expr '$<Cumsum(revenue)>' -I\n  bianfu aug -f data.csv --pos 1 --expr '$<Minus(revenue, cost)>' --name profit\n\nWithout -I the augmented CSV is written to standard output. With -I the input file is replaced in place."
)]
pub struct AugArgs {
    /// CSV file to read.
    #[arg(short, long, value_name = "FILE")]
    pub file: PathBuf,

    /// Zero-based position at which to insert the new column.
    #[arg(long, value_name = "INDEX")]
    pub pos: usize,

    /// Computation expression, e.g. '$<Cumsum(revenue)>'.
    #[arg(long, value_name = "EXPR")]
    pub expr: String,

    /// Name for the new column. Defaults to the expression with '$' removed.
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,

    /// Substitute the input file in place instead of writing to stdout.
    #[arg(short = 'I', long = "in-place")]
    pub in_place: bool,
}

/// Accept the single-dash `-yright` spelling shown in the specification, while
/// still supporting clap's conventional `--yright`.
pub fn preprocess_args<I>(args: I) -> Vec<String>
where
    I: IntoIterator<Item = String>,
{
    args.into_iter()
        .map(|argument| {
            if argument == "-yright" {
                "--yright".to_string()
            } else if let Some(value) = argument.strip_prefix("-yright=") {
                format!("--yright={value}")
            } else {
                argument
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    fn parse(values: &[&str]) -> Command {
        Cli::try_parse_from(preprocess_args(args(values)))
            .unwrap()
            .command
    }

    fn parse_plot(values: &[&str]) -> PlotArgs {
        match parse(values) {
            Command::Plot(args) => args,
            other => panic!("expected plot, got {other:?}"),
        }
    }

    fn parse_aug(values: &[&str]) -> AugArgs {
        match parse(values) {
            Command::Aug(args) => args,
            other => panic!("expected aug, got {other:?}"),
        }
    }

    #[test]
    fn parses_plot_subcommand_and_splits_series() {
        let plot = parse_plot(&[
            "bianfu",
            "plot",
            "--file",
            "data.csv",
            "-x",
            "date",
            "-y",
            "revenue:cost",
            "--yright",
            "temperature",
        ]);

        assert_eq!(plot.file, Some(PathBuf::from("data.csv")));
        assert_eq!(plot.x, "date");
        assert_eq!(plot.y, vec!["revenue", "cost"]);
        assert_eq!(plot.yright, vec!["temperature"]);
    }

    #[test]
    fn accepts_single_dash_yright_alias() {
        let plot = parse_plot(&[
            "bianfu",
            "plot",
            "-x",
            "date",
            "-y",
            "revenue",
            "-yright",
            "temperature",
        ]);

        assert_eq!(plot.yright, vec!["temperature"]);
    }

    #[test]
    fn accepts_equals_form_of_yright_alias() {
        let plot = parse_plot(&[
            "bianfu",
            "plot",
            "-x",
            "date",
            "-y",
            "revenue",
            "-yright=headcount",
        ]);

        assert_eq!(plot.yright, vec!["headcount"]);
    }

    #[test]
    fn plot_y_accepts_expression_specs() {
        let plot = parse_plot(&[
            "bianfu",
            "plot",
            "-x",
            "date",
            "-y",
            "$<Cumsum(revenue)>:revenue",
        ]);

        assert_eq!(plot.y, vec!["$<Cumsum(revenue)>", "revenue"]);
    }

    #[test]
    fn parses_aug_subcommand() {
        let aug = parse_aug(&[
            "bianfu",
            "aug",
            "-f",
            "data.csv",
            "--pos",
            "2",
            "--expr",
            "$<Cumsum(revenue)>",
        ]);

        assert_eq!(aug.file, PathBuf::from("data.csv"));
        assert_eq!(aug.pos, 2);
        assert_eq!(aug.expr, "$<Cumsum(revenue)>");
        assert_eq!(aug.name, None);
        assert!(!aug.in_place);
    }

    #[test]
    fn parses_aug_in_place_flag() {
        let aug = parse_aug(&[
            "bianfu",
            "aug",
            "-f",
            "data.csv",
            "--pos",
            "2",
            "--expr",
            "$<Cumsum(revenue)>",
            "-I",
        ]);

        assert!(aug.in_place);
    }

    #[test]
    fn parses_aug_in_place_long_flag() {
        let aug = parse_aug(&[
            "bianfu",
            "aug",
            "-f",
            "data.csv",
            "--pos",
            "2",
            "--expr",
            "$<Cumsum(revenue)>",
            "--in-place",
        ]);

        assert!(aug.in_place);
    }

    #[test]
    fn parses_aug_name_override() {
        let aug = parse_aug(&[
            "bianfu",
            "aug",
            "-f",
            "data.csv",
            "--pos",
            "0",
            "--expr",
            "$<Minus(a, b)>",
            "--name",
            "delta",
        ]);

        assert_eq!(aug.name.as_deref(), Some("delta"));
    }

    #[test]
    fn aug_requires_a_file() {
        let error = Cli::try_parse_from(["bianfu", "aug", "--pos", "0", "--expr", "$<Cumsum(a)>"])
            .unwrap_err();

        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
    }

    #[test]
    fn requires_a_subcommand() {
        assert!(Cli::try_parse_from(["bianfu"]).is_err());
    }

    #[test]
    fn accepts_plot_specific_help() {
        let error = Cli::try_parse_from(["bianfu", "plot", "--help"]).unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::DisplayHelp);
    }

    #[test]
    fn accepts_aug_specific_help() {
        let error = Cli::try_parse_from(["bianfu", "aug", "--help"]).unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::DisplayHelp);
    }
}
