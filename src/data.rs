use std::collections::{HashMap, HashSet};
use std::io::Read;

use anyhow::{Context, Result, anyhow, bail};

use crate::expr;

/// A single plotted column.
#[derive(Clone, Debug)]
pub struct Series {
    pub label: String,
    /// Values aligned with [`Dataset::x`]. `None` marks a missing/non-numeric cell.
    pub values: Vec<Option<f64>>,
}

/// The x axis can either be numeric or categorical.
#[derive(Clone, Debug)]
pub enum XValues {
    Numeric(Vec<f64>),
    Categorical(Vec<String>),
}

impl XValues {
    pub fn len(&self) -> usize {
        match self {
            Self::Numeric(values) => values.len(),
            Self::Categorical(values) => values.len(),
        }
    }

    pub fn numeric_value(&self, index: usize) -> Option<f64> {
        match self {
            Self::Numeric(values) => values.get(index).copied(),
            Self::Categorical(_) => None,
        }
    }

    pub fn label(&self, index: usize) -> String {
        match self {
            Self::Numeric(values) => values
                .get(index)
                .map(|value| format_number(*value))
                .unwrap_or_default(),
            Self::Categorical(values) => values.get(index).cloned().unwrap_or_default(),
        }
    }
}

/// Everything needed to render a chart.
#[derive(Clone, Debug)]
pub struct Dataset {
    pub x_label: String,
    pub x: XValues,
    pub left: Vec<Series>,
    pub right: Vec<Series>,
    /// Rows dropped because they had no usable values.
    pub skipped_rows: usize,
    /// Non-empty cells that could not be parsed as a number.
    pub invalid_values: usize,
}

impl Dataset {
    pub fn series(&self) -> impl Iterator<Item = &Series> {
        self.left.iter().chain(self.right.iter())
    }

    pub fn row_count(&self) -> usize {
        self.x.len()
    }
}

/// Read a CSV from `reader`, using the first row as the header.
///
/// `x_label` selects the x column, `y_labels` selects series drawn against the
/// left axis and `yright_labels` selects series drawn against the right axis.
/// Any of these may be a `$<...>` expression instead of a bare column name.
pub fn read_dataset<R: Read>(
    reader: R,
    x_label: &str,
    y_labels: &[String],
    yright_labels: &[String],
) -> Result<Dataset> {
    if y_labels.is_empty() && yright_labels.is_empty() {
        return Err(anyhow!("at least one y column is required"));
    }

    let mut csv = csv::ReaderBuilder::new().flexible(true).from_reader(reader);

    let raw_headers = csv
        .headers()
        .context("could not read the CSV header row")?
        .clone();

    if raw_headers.is_empty() {
        return Err(anyhow!("the CSV has no header row"));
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

    let header_set: HashSet<String> = headers.iter().cloned().collect();

    let mut rows: Vec<Vec<String>> = Vec::new();
    for (record_index, record) in csv.records().enumerate() {
        let record = record.with_context(|| {
            format!(
                "could not read CSV record {} (line {})",
                record_index + 1,
                record_index + 2
            )
        })?;
        rows.push(record.iter().map(|field| field.to_string()).collect());
    }

    let x_spec = ParsedX::parse(x_label, &headers, &header_set)?;
    let mut y_specs = Vec::with_capacity(y_labels.len() + yright_labels.len());
    let mut invalid_values = 0usize;

    for label in y_labels {
        y_specs.push(ParsedY::parse(
            label,
            &headers,
            &header_set,
            &rows,
            &mut invalid_values,
        )?);
    }
    let left_count = y_specs.len();
    for label in yright_labels {
        y_specs.push(ParsedY::parse(
            label,
            &headers,
            &header_set,
            &rows,
            &mut invalid_values,
        )?);
    }

    let has_expression_series = y_specs.iter().any(ParsedY::is_expression);
    let mut keep = Vec::with_capacity(rows.len());
    let mut skipped_rows = 0usize;

    for (row_index, row) in rows.iter().enumerate() {
        let x_empty = x_spec.is_empty_at(row);
        let any_plain_value = y_specs
            .iter()
            .any(|spec| spec.has_plain_value_at(row_index));
        let keep_row = !x_empty && (has_expression_series || any_plain_value);

        if !keep_row {
            skipped_rows += 1;
        }
        keep.push(keep_row);
    }

    if !keep.iter().any(|keep_row| *keep_row) {
        return Err(anyhow!("the CSV contains no data rows with numeric values"));
    }

    retain_rows(&mut rows, &keep);
    for spec in &mut y_specs {
        if let ParsedY::Column { values, .. } = spec {
            retain_rows(values, &keep);
        }
    }

    let resolved_x_label = x_spec.label().to_string();
    let x = match x_spec {
        ParsedX::Column { index, .. } => {
            let texts: Vec<String> = rows
                .iter()
                .map(|row| {
                    row.get(index)
                        .map(String::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string()
                })
                .collect();
            let numbers: Vec<Option<f64>> = texts
                .iter()
                .map(|text| text.parse::<f64>().ok().filter(|value| value.is_finite()))
                .collect();

            if numbers.iter().all(Option::is_some) {
                XValues::Numeric(numbers.into_iter().flatten().collect())
            } else {
                XValues::Categorical(texts)
            }
        }
        ParsedX::Expression { parsed, .. } => {
            XValues::Numeric(evaluate_expression(&parsed, &headers, &rows)?)
        }
    };

    let mut resolved = Vec::with_capacity(y_specs.len());
    for spec in y_specs {
        match spec {
            ParsedY::Column { label, values } => resolved.push(Series { label, values }),
            ParsedY::Expression { label, parsed } => {
                let values = evaluate_expression(&parsed, &headers, &rows)?;
                resolved.push(Series {
                    label,
                    values: values.into_iter().map(Some).collect(),
                });
            }
        }
    }

    let right = resolved.split_off(left_count);
    let left = resolved;

    Ok(Dataset {
        x_label: resolved_x_label,
        x,
        left,
        right,
        skipped_rows,
        invalid_values,
    })
}

enum ParsedX {
    Column {
        label: String,
        index: usize,
    },
    Expression {
        label: String,
        parsed: expr::ParsedExpr,
    },
}

impl ParsedX {
    fn parse(spec: &str, headers: &[String], header_set: &HashSet<String>) -> Result<Self> {
        let spec = spec.trim();

        if is_expression(spec) {
            Ok(Self::Expression {
                label: spec.to_string(),
                parsed: expr::parse(spec, header_set)?,
            })
        } else {
            Ok(Self::Column {
                label: spec.to_string(),
                index: column_index(headers, spec)?,
            })
        }
    }

    fn label(&self) -> &str {
        match self {
            Self::Column { label, .. } | Self::Expression { label, .. } => label,
        }
    }

    fn is_empty_at(&self, row: &[String]) -> bool {
        match self {
            Self::Column { index, .. } => row
                .get(*index)
                .map(|value| value.trim().is_empty())
                .unwrap_or(true),
            Self::Expression { .. } => false,
        }
    }
}

enum ParsedY {
    Column {
        label: String,
        values: Vec<Option<f64>>,
    },
    Expression {
        label: String,
        parsed: expr::ParsedExpr,
    },
}

impl ParsedY {
    fn parse(
        spec: &str,
        headers: &[String],
        header_set: &HashSet<String>,
        rows: &[Vec<String>],
        invalid_values: &mut usize,
    ) -> Result<Self> {
        let spec = spec.trim();

        if is_expression(spec) {
            Ok(Self::Expression {
                label: spec.to_string(),
                parsed: expr::parse(spec, header_set)?,
            })
        } else {
            let index = column_index(headers, spec)?;
            Ok(Self::Column {
                label: spec.to_string(),
                values: parse_optional_column(rows, index, invalid_values),
            })
        }
    }

    fn is_expression(&self) -> bool {
        matches!(self, Self::Expression { .. })
    }

    fn has_plain_value_at(&self, row_index: usize) -> bool {
        match self {
            Self::Column { values, .. } => values.get(row_index).copied().flatten().is_some(),
            Self::Expression { .. } => false,
        }
    }
}

fn is_expression(spec: &str) -> bool {
    spec.trim_start().starts_with('$')
}

fn column_index(headers: &[String], label: &str) -> Result<usize> {
    headers
        .iter()
        .position(|header| header == label)
        .ok_or_else(|| {
            anyhow!(
                "column {:?} was not found. Available columns: {}",
                label,
                headers
                    .iter()
                    .map(|header| format!("{header:?}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
}

fn parse_optional_column(
    rows: &[Vec<String>],
    index: usize,
    invalid_values: &mut usize,
) -> Vec<Option<f64>> {
    rows.iter()
        .map(|row| {
            let raw = row.get(index).map(String::as_str).unwrap_or("").trim();

            if raw.is_empty() {
                return None;
            }

            match raw.parse::<f64>() {
                Ok(value) if value.is_finite() => Some(value),
                _ => {
                    *invalid_values += 1;
                    None
                }
            }
        })
        .collect()
}

fn parse_required_column(rows: &[Vec<String>], index: usize, label: &str) -> Result<Vec<f64>> {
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

fn evaluate_expression(
    parsed: &expr::ParsedExpr,
    headers: &[String],
    rows: &[Vec<String>],
) -> Result<Vec<f64>> {
    let mut columns = HashMap::new();

    for label in &parsed.labels {
        let index = headers
            .iter()
            .position(|header| header == label)
            .ok_or_else(|| anyhow!("column {label:?} was not found"))?;
        columns.insert(label.clone(), parse_required_column(rows, index, label)?);
    }

    let values = expr::evaluate(&parsed.call, &columns)?;
    if values.len() != rows.len() {
        bail!(
            "expression produced {} values for {} data rows",
            values.len(),
            rows.len()
        );
    }

    Ok(values)
}

fn retain_rows<T>(values: &mut Vec<T>, keep: &[bool]) {
    let mut index = 0usize;
    values.retain(|_| {
        let keep_row = keep.get(index).copied().unwrap_or(false);
        index += 1;
        keep_row
    });
}

/// Compact number formatting used for tick labels and titles.
pub fn format_number(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }

    let magnitude = value.abs();
    if magnitude >= 1_000_000.0 || magnitude < 0.001 {
        return format!("{value:.2e}");
    }

    let digits_before_decimal = magnitude.log10().floor() as i32 + 1;
    let decimals = (4 - digits_before_decimal).clamp(0, 6) as usize;

    let mut text = format!("{value:.decimals$}");
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn labels(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn parses_categorical_x_and_multiple_series() {
        let csv = "day,revenue,cost\nMon,10,4\nTue,12,5\nWed,9,3\n";
        let data =
            read_dataset(Cursor::new(csv), "day", &labels(&["revenue", "cost"]), &[]).unwrap();

        assert_eq!(data.x_label, "day");
        assert_eq!(data.row_count(), 3);
        assert!(matches!(data.x, XValues::Categorical(_)));
        assert_eq!(data.left.len(), 2);
        assert_eq!(data.right.len(), 0);
        assert_eq!(data.left[0].values, vec![Some(10.0), Some(12.0), Some(9.0)]);
        assert_eq!(data.left[1].values, vec![Some(4.0), Some(5.0), Some(3.0)]);
        assert_eq!(data.skipped_rows, 0);
    }

    #[test]
    fn detects_numeric_x_values() {
        let csv = "t,a\n1,5\n2,7\n3,9\n";
        let data = read_dataset(Cursor::new(csv), "t", &labels(&["a"]), &[]).unwrap();

        match data.x {
            XValues::Numeric(values) => assert_eq!(values, vec![1.0, 2.0, 3.0]),
            XValues::Categorical(_) => panic!("expected numeric x axis"),
        }
    }

    #[test]
    fn missing_values_are_preserved_and_empty_rows_are_skipped() {
        let csv = "t,a,b\n1,5,\n2,,\n3,9,12\ntrailing,1,2\n";
        let data = read_dataset(Cursor::new(csv), "t", &labels(&["a", "b"]), &[]).unwrap();

        assert_eq!(data.row_count(), 3);
        assert_eq!(data.skipped_rows, 1);
        assert_eq!(data.left[0].values, vec![Some(5.0), Some(9.0), Some(1.0)]);
        assert_eq!(data.left[1].values, vec![None, Some(12.0), Some(2.0)]);
    }

    #[test]
    fn invalid_numbers_are_counted() {
        let csv = "t,a,b\n1,5,1\n2,oops,2\n3,9,3\n";
        let data = read_dataset(Cursor::new(csv), "t", &labels(&["a", "b"]), &[]).unwrap();

        assert_eq!(data.invalid_values, 1);
        assert_eq!(data.left[0].values, vec![Some(5.0), None, Some(9.0)]);
        assert_eq!(data.left[1].values, vec![Some(1.0), Some(2.0), Some(3.0)]);
    }

    #[test]
    fn right_axis_columns_are_separated() {
        let csv = "t,a,b\n1,5,50\n2,7,70\n";
        let data = read_dataset(Cursor::new(csv), "t", &labels(&["a"]), &labels(&["b"])).unwrap();

        assert_eq!(data.left.len(), 1);
        assert_eq!(data.right.len(), 1);
        assert_eq!(data.left[0].label, "a");
        assert_eq!(data.right[0].label, "b");
    }

    #[test]
    fn missing_column_is_an_error() {
        let csv = "t,a\n1,5\n";
        let error = read_dataset(Cursor::new(csv), "t", &labels(&["b"]), &[]).unwrap_err();
        assert!(error.to_string().contains("column \"b\" was not found"));
        assert!(error.to_string().contains("\"a\""));
    }

    #[test]
    fn empty_input_is_an_error() {
        let error = read_dataset(Cursor::new(""), "t", &labels(&["a"]), &[]).unwrap_err();
        assert!(error.to_string().contains("header row"));
    }

    #[test]
    fn formats_numbers_compactly() {
        assert_eq!(format_number(0.0), "0");
        assert_eq!(format_number(2.5), "2.5");
        assert_eq!(format_number(1000.0), "1000");
        assert_eq!(format_number(0.00001), "1.00e-5");
    }

    #[test]
    fn evaluates_expression_series_next_to_plain_columns() {
        let csv = "date,revenue\n2024-01-01,1\n2024-01-02,2\n2024-01-03,3\n";
        let data = read_dataset(
            Cursor::new(csv),
            "date",
            &labels(&["$<Cumsum(revenue)>", "revenue"]),
            &[],
        )
        .unwrap();

        assert_eq!(data.left.len(), 2);
        assert_eq!(data.left[0].label, "$<Cumsum(revenue)>");
        assert_eq!(data.left[0].values, vec![Some(1.0), Some(3.0), Some(6.0)]);
        assert_eq!(data.left[1].values, vec![Some(1.0), Some(2.0), Some(3.0)]);
    }

    #[test]
    fn evaluates_nested_expression_series() {
        let csv = "date,revenue\n2024-01-01,1\n2024-01-02,2\n2024-01-03,3\n";
        let data = read_dataset(
            Cursor::new(csv),
            "date",
            &labels(&["$<Minus(Cumsum(revenue), $1)>"]),
            &[],
        )
        .unwrap();

        assert_eq!(data.left[0].values, vec![Some(-2.0), Some(0.0), Some(3.0)]);
    }

    #[test]
    fn evaluates_expression_x_axis() {
        let csv = "t,a\n1,10\n2,20\n3,30\n";
        let data = read_dataset(Cursor::new(csv), "$<Plus(t, 1)>", &labels(&["a"]), &[]).unwrap();

        match data.x {
            XValues::Numeric(values) => assert_eq!(values, vec![2.0, 3.0, 4.0]),
            XValues::Categorical(_) => panic!("expected numeric x axis"),
        }
        assert_eq!(data.x_label, "$<Plus(t, 1)>");
    }

    #[test]
    fn evaluates_right_axis_expressions() {
        let csv = "t,a,b\n1,5,10\n2,7,20\n";
        let data = read_dataset(
            Cursor::new(csv),
            "t",
            &labels(&["a"]),
            &labels(&["$<Neg(b)>"]),
        )
        .unwrap();

        assert_eq!(data.right.len(), 1);
        assert_eq!(data.right[0].label, "$<Neg(b)>");
        assert_eq!(data.right[0].values, vec![Some(-10.0), Some(-20.0)]);
    }

    #[test]
    fn expression_referencing_a_missing_value_is_an_error() {
        let csv = "t,a\n1,5\n2,\n3,9\n";
        let error =
            read_dataset(Cursor::new(csv), "t", &labels(&["$<Cumsum(a)>"]), &[]).unwrap_err();

        assert!(error.to_string().contains("empty value"));
    }

    #[test]
    fn expression_with_unknown_column_is_an_error() {
        let csv = "t,a\n1,5\n";
        let error =
            read_dataset(Cursor::new(csv), "t", &labels(&["$<Cumsum(missing)>"]), &[]).unwrap_err();

        assert!(error.to_string().contains("unknown column or constant"));
    }
}
