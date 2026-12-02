use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use csv::{ReaderBuilder, WriterBuilder};
use tempfile::NamedTempFile;

use crate::cli::AugArgs;
use crate::expr;

/// Run `bianfu aug`, writing the augmented CSV to standard output, or replacing
/// the input file when `-I` is given.
pub fn run(args: &AugArgs) -> Result<()> {
    if args.in_place {
        run_in_place(args)
    } else {
        let input = File::open(&args.file)
            .with_context(|| format!("could not open {}", args.file.display()))?;
        let stdout = io::stdout();

        augment(
            input,
            stdout.lock(),
            args.pos,
            &args.expr,
            args.name.as_deref(),
        )
    }
}

fn run_in_place(args: &AugArgs) -> Result<()> {
    let input = File::open(&args.file)
        .with_context(|| format!("could not open {}", args.file.display()))?;
    let permissions = input
        .metadata()
        .with_context(|| format!("could not inspect {}", args.file.display()))?
        .permissions();

    let parent = args
        .file
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    let mut temporary = NamedTempFile::new_in(parent).with_context(|| {
        format!(
            "could not create a temporary file in {} for in-place editing",
            parent.display()
        )
    })?;

    // If augmentation fails, the temporary file is removed and the original is
    // left untouched.
    augment(
        input,
        temporary.as_file_mut(),
        args.pos,
        &args.expr,
        args.name.as_deref(),
    )?;

    temporary
        .as_file()
        .set_permissions(permissions)
        .context("could not preserve the input file permissions")?;
    temporary
        .as_file()
        .sync_all()
        .context("could not flush the temporary file")?;

    temporary.persist(&args.file).map_err(|error| {
        anyhow!(
            "could not replace {} in place: {error}",
            args.file.display()
        )
    })?;

    Ok(())
}

fn augment<R: Read, W: Write>(
    reader: R,
    writer: W,
    position: usize,
    expression: &str,
    name: Option<&str>,
) -> Result<()> {
    let mut csv = ReaderBuilder::new().from_reader(reader);
    let raw_headers = csv
        .headers()
        .context("could not read the CSV header row")?
        .clone();

    if raw_headers.is_empty() {
        bail!("the CSV has no header row");
    }

    let headers: Vec<String> = raw_headers
        .iter()
        .enumerate()
        .map(|(index, header)| {
            let header = header.trim();
            if index == 0 {
                header.trim_start_matches('\u{feff}').to_string()
            } else {
                header.to_string()
            }
        })
        .collect();

    for header in &headers {
        if header.contains('$') {
            bail!("column name {header:?} contains '$', which is reserved for expressions");
        }
    }

    if position > headers.len() {
        bail!(
            "position {position} is out of range; expected 0..={} for a CSV with {} columns",
            headers.len(),
            headers.len()
        );
    }

    let mut rows: Vec<Vec<String>> = Vec::new();
    for (index, record) in csv.records().enumerate() {
        let record =
            record.with_context(|| format!("could not read CSV data row {}", index + 1))?;
        rows.push(record.iter().map(|field| field.to_string()).collect());
    }

    let header_set: HashSet<String> = headers.iter().cloned().collect();
    let parsed = expr::parse(expression, &header_set)?;

    let mut columns = HashMap::new();
    for label in &parsed.labels {
        let column_index = headers
            .iter()
            .position(|header| header == label)
            .ok_or_else(|| anyhow!("column {label:?} was not found"))?;
        columns.insert(label.clone(), parse_column(&rows, column_index, label)?);
    }

    let values = expr::evaluate(&parsed.call, &columns)?;
    if values.len() != rows.len() {
        bail!(
            "expression produced {} values for {} data rows",
            values.len(),
            rows.len()
        );
    }

    let new_name = match name {
        Some(name) => {
            let name = name.trim();
            if name.is_empty() {
                bail!("new column name cannot be empty");
            }
            if name.contains('$') {
                bail!("column names cannot contain '$'");
            }
            name.to_string()
        }
        None => default_column_name(expression),
    };

    if headers.iter().any(|header| header == &new_name) {
        bail!("column {new_name:?} already exists; use --name to choose another name");
    }

    let mut writer = WriterBuilder::new().from_writer(writer);

    let mut output_headers = headers.clone();
    output_headers.insert(position, new_name);
    writer
        .write_record(&output_headers)
        .context("could not write the CSV header")?;

    for (row_index, row) in rows.iter().enumerate() {
        let mut output_row = row.clone();
        output_row.insert(position, format_value(values[row_index]));
        writer
            .write_record(&output_row)
            .with_context(|| format!("could not write CSV data row {}", row_index + 1))?;
    }

    writer.flush().context("could not flush the CSV output")?;
    Ok(())
}

fn parse_column(rows: &[Vec<String>], index: usize, label: &str) -> Result<Vec<f64>> {
    let mut values = Vec::with_capacity(rows.len());

    for (row_index, row) in rows.iter().enumerate() {
        let raw = row.get(index).map(String::as_str).unwrap_or("").trim();

        if raw.is_empty() {
            bail!(
                "column {label:?} has an empty value at data row {}",
                row_index + 1
            );
        }

        let value = raw.parse::<f64>().with_context(|| {
            format!(
                "column {label:?} has a non-numeric value {raw:?} at data row {}",
                row_index + 1
            )
        })?;

        if !value.is_finite() {
            bail!(
                "column {label:?} has a non-finite value {raw:?} at data row {}",
                row_index + 1
            );
        }

        values.push(value);
    }

    Ok(values)
}

fn format_value(value: f64) -> String {
    if value == 0.0 {
        "0".to_string()
    } else {
        format!("{value}")
    }
}

fn default_column_name(expression: &str) -> String {
    let expression = expression.trim();
    let inner = if expression.starts_with("$<") && expression.ends_with('>') {
        &expression[2..expression.len() - 1]
    } else {
        expression
    };

    let name = inner.replace('$', "");
    let name = name.trim();

    if name.is_empty() {
        "aug".to_string()
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn run_aug(
        input: &str,
        position: usize,
        expression: &str,
        name: Option<&str>,
    ) -> Result<String> {
        let mut output = Vec::new();
        augment(
            Cursor::new(input.as_bytes()),
            &mut output,
            position,
            expression,
            name,
        )?;
        Ok(String::from_utf8(output).unwrap())
    }

    fn records(csv: &str) -> Vec<Vec<String>> {
        csv::ReaderBuilder::new()
            .has_headers(false)
            .from_reader(csv.as_bytes())
            .records()
            .map(|record| {
                record
                    .unwrap()
                    .iter()
                    .map(|field| field.to_string())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn appends_a_cumsum_column() {
        let output = run_aug(
            "date,value\n2024-01-01,1\n2024-01-02,2\n2024-01-03,3\n",
            2,
            "$<Cumsum(value)>",
            None,
        )
        .unwrap();

        assert_eq!(
            records(&output),
            vec![
                vec!["date", "value", "Cumsum(value)"],
                vec!["2024-01-01", "1", "1"],
                vec!["2024-01-02", "2", "3"],
                vec!["2024-01-03", "3", "6"],
            ]
        );
    }

    #[test]
    fn inserts_in_the_middle_with_a_custom_name() {
        let output = run_aug("a,b\n5,2\n7,3\n", 1, "$<Minus(a, $0)>", Some("delta")).unwrap();

        assert_eq!(
            records(&output),
            vec![
                vec!["a", "delta", "b"],
                vec!["5", "0", "2"],
                vec!["7", "2", "3"],
            ]
        );
    }

    #[test]
    fn supports_nested_expressions() {
        let output = run_aug("a\n1\n2\n3\n", 1, "$<Plus(Cumsum(a), 10)>", None).unwrap();

        assert_eq!(
            records(&output),
            vec![
                vec!["a", "Plus(Cumsum(a), 10)"],
                vec!["1", "11"],
                vec!["2", "13"],
                vec!["3", "16"],
            ]
        );
    }

    #[test]
    fn only_referenced_columns_must_be_numeric() {
        let input = "a,b\n1,hello\n2,world\n";

        let output = run_aug(input, 2, "$<Cumsum(a)>", None).unwrap();
        assert_eq!(
            records(&output),
            vec![
                vec!["a", "b", "Cumsum(a)"],
                vec!["1", "hello", "1"],
                vec!["2", "world", "3"],
            ]
        );

        let error = run_aug(input, 2, "$<Cumsum(b)>", None).unwrap_err();
        assert!(error.to_string().contains("non-numeric value"));
    }

    #[test]
    fn dollar_sign_in_an_input_header_is_rejected() {
        let error = run_aug("a,$b\n1,2\n", 2, "$<Cumsum(a)>", None).unwrap_err();
        assert!(error.to_string().contains("contains '$'"));
    }

    #[test]
    fn position_must_be_in_range() {
        let error = run_aug("a,b\n1,2\n", 3, "$<Cumsum(a)>", None).unwrap_err();
        assert!(error.to_string().contains("out of range"));
    }

    #[test]
    fn duplicate_column_names_are_rejected() {
        let error = run_aug("a,b\n1,2\n", 2, "$<Cumsum(a)>", Some("b")).unwrap_err();
        assert!(error.to_string().contains("already exists"));
    }

    #[test]
    fn empty_data_is_allowed() {
        let output = run_aug("a,b\n", 1, "$<Cumsum(a)>", Some("c")).unwrap();
        assert_eq!(records(&output), vec![vec!["a", "c", "b"]]);
    }

    #[test]
    fn in_place_replaces_the_input_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("data.csv");
        std::fs::write(&path, "a\n1\n2\n").unwrap();

        let args = AugArgs {
            file: path.clone(),
            pos: 1,
            expr: "$<Cumsum(a)>".to_string(),
            name: Some("cum".to_string()),
            in_place: true,
        };

        run(&args).unwrap();

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a,cum\n1,1\n2,3\n");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn in_place_failure_leaves_the_input_file_untouched() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("data.csv");
        let original = "a\n1\n2\n";
        std::fs::write(&path, original).unwrap();

        let args = AugArgs {
            file: path.clone(),
            pos: 1,
            expr: "$<Div(a, 0)>".to_string(),
            name: None,
            in_place: true,
        };

        assert!(run(&args).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }
}
