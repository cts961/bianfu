use std::sync::Arc;

use gpui::{
    App, Application, Bounds, Context, FontWeight, PathBuilder, Pixels, Render, Rgba,
    TitlebarOptions, Window, WindowBounds, WindowOptions, canvas, div, point, prelude::*, px,
    relative, rgb, size,
};
use gpui::{Div, transparent_black};

use crate::data::{Dataset, XValues, format_number};

const BACKGROUND: u32 = 0x0b0f17;
const PANEL: u32 = 0x10151f;
const GRID: u32 = 0x252c3a;
const AXIS: u32 = 0x3b4557;
const ZERO_LINE: u32 = 0x55617a;
const TEXT: u32 = 0xe6e9f0;
const MUTED: u32 = 0x8b95a7;
const MAX_X_LABEL_CHARS: usize = 14;

const PALETTE: [u32; 10] = [
    0x60a5fa, // blue
    0xf87171, // red
    0x34d399, // emerald
    0xfbbf24, // amber
    0xa78bfa, // violet
    0x22d3ee, // cyan
    0xf472b6, // pink
    0xfb923c, // orange
    0x4ade80, // green
    0xc084fc, // purple
];

/// The GPUI view that owns the loaded data and draws the chart.
pub struct ChartView {
    data: Arc<Dataset>,
    title: String,
}

impl ChartView {
    fn new(data: Dataset, title: String) -> Self {
        Self {
            data: Arc::new(data),
            title,
        }
    }
}

impl Render for ChartView {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let data = self.data.clone();
        let max_categorical_ticks = match &data.x {
            XValues::Categorical(labels) => {
                max_categorical_ticks(labels, f32::from(window.viewport_size().width))
            }
            XValues::Numeric(_) => 0,
        };
        let x_axis = XAxis::from_dataset(&data, max_categorical_ticks);

        let left_scale = AxisScale::from_values(
            data.left
                .iter()
                .flat_map(|series| series.values.iter().flatten().copied()),
        );

        let right_scale = if data.right.is_empty() {
            None
        } else {
            Some(AxisScale::from_values(
                data.right
                    .iter()
                    .flat_map(|series| series.values.iter().flatten().copied()),
            ))
        };

        let colors = series_colors(&data);

        let canvas_data = data.clone();
        let canvas_x_axis = x_axis.clone();
        let canvas_left_scale = left_scale.clone();
        let canvas_right_scale = right_scale.clone();
        let canvas_colors = colors.clone();

        let plot = canvas(
            move |_bounds, _window, _cx| {},
            move |bounds, _, window, _cx| {
                paint_chart(
                    bounds,
                    &canvas_data,
                    &canvas_x_axis,
                    &canvas_left_scale,
                    canvas_right_scale.as_ref(),
                    &canvas_colors,
                    window,
                );
            },
        )
        .size_full();

        let series_count = data.left.len() + data.right.len();
        let subtitle = format!(
            "{} rows  ·  x: {}  ·  {} series",
            data.row_count(),
            data.x_label,
            series_count
        );

        let left_legend = data
            .left
            .iter()
            .enumerate()
            .map(|(index, series)| {
                (
                    series.label.clone(),
                    colors[index],
                    if right_scale.is_some() { "left" } else { "" },
                )
            })
            .collect::<Vec<_>>();

        let right_legend = data
            .right
            .iter()
            .enumerate()
            .map(|(index, series)| {
                (
                    series.label.clone(),
                    colors[data.left.len() + index],
                    "right",
                )
            })
            .collect::<Vec<_>>();

        let footer = if right_scale.is_some() {
            "Solid lines use the left axis  ·  dashed lines use the right axis"
        } else {
            "All series use the left axis"
        };

        div()
            .size_full()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(TEXT))
            .p_6()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(TEXT))
                            .child(self.title.clone()),
                    )
                    .child(div().text_sm().text_color(rgb(MUTED)).child(subtitle)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(legend_row(left_legend))
                    .child(legend_row(right_legend)),
            )
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .gap_2()
                    .child(y_label_column(&left_scale, true).w(px(56.0)))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().flex_1().overflow_hidden().child(plot))
                            .child(x_label_row(&data, &x_axis)),
                    )
                    .child(match &right_scale {
                        Some(scale) => y_label_column(scale, false).w(px(56.0)),
                        None => div().w(px(8.0)),
                    }),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(footer)
                    .child("Close the window to exit"),
            )
    }
}

/// Open the chart in a native GPUI window.
pub fn run(data: Dataset, title: String, width: f32, height: f32) -> anyhow::Result<()> {
    let window_title = title.clone();
    let width = width.clamp(480.0, 4000.0);
    let height = height.clamp(320.0, 4000.0);

    Application::new().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
        let view_data = data.clone();
        let view_title = title.clone();

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(window_title.clone().into()),
                    ..Default::default()
                }),
                focus: true,
                ..Default::default()
            },
            move |_window, cx| cx.new(|_| ChartView::new(view_data.clone(), view_title.clone())),
        )
        .expect("failed to open the chart window");

        cx.on_window_closed(|cx| cx.quit()).detach();
        cx.activate(true);
    });

    Ok(())
}

fn series_colors(data: &Dataset) -> Vec<Rgba> {
    (0..data.left.len() + data.right.len())
        .map(|index| rgb(PALETTE[index % PALETTE.len()]))
        .collect()
}

fn legend_row(items: Vec<(String, Rgba, &'static str)>) -> Div {
    let row = div().flex().flex_wrap().gap_3().items_center();

    row.children(items.into_iter().map(|(label, color, axis)| {
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(div().w(px(18.0)).h(px(3.0)).bg(color))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child(if axis.is_empty() {
                        label
                    } else {
                        format!("{label} ({axis})")
                    }),
            )
    }))
}

fn y_label_column(scale: &AxisScale, left_side: bool) -> Div {
    let column = div()
        .h_full()
        .flex()
        .flex_col()
        .justify_between()
        .text_xs()
        .text_color(rgb(MUTED));

    let column = if left_side {
        column.items_end().pr_2()
    } else {
        column.items_start().pl_2()
    };

    column.children(
        scale
            .ticks
            .iter()
            .rev()
            .map(|tick| div().whitespace_nowrap().child(format_number(*tick))),
    )
}

fn x_label_row(data: &Dataset, x_axis: &XAxis) -> Div {
    let row = div()
        .w_full()
        .h(px(18.0))
        .flex()
        .items_center()
        .text_xs()
        .text_color(rgb(MUTED));

    match x_axis {
        XAxis::Numeric { ticks, .. } => row.justify_between().children(
            ticks
                .iter()
                .map(|tick| div().whitespace_nowrap().child(format_number(*tick))),
        ),
        XAxis::Categorical {
            count,
            tick_indices,
        } => {
            let mut row = row.relative();

            for (position, index) in tick_indices.iter().enumerate() {
                let label = truncate(&data.x.label(*index), MAX_X_LABEL_CHARS);
                let is_first = position == 0;
                let is_last = position + 1 == tick_indices.len();

                let cell = if is_first {
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .h_full()
                        .flex()
                        .items_center()
                        .whitespace_nowrap()
                        .child(label)
                } else if is_last {
                    div()
                        .absolute()
                        .right_0()
                        .top_0()
                        .h_full()
                        .flex()
                        .items_center()
                        .whitespace_nowrap()
                        .child(label)
                } else {
                    let fraction = if *count <= 1 {
                        0.0
                    } else {
                        *index as f32 / (*count - 1) as f32
                    };

                    div()
                        .absolute()
                        .left(relative(fraction))
                        .top_0()
                        .h_full()
                        .w(px(96.0))
                        .ml(px(-48.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .whitespace_nowrap()
                        .child(label)
                };

                row = row.child(cell);
            }

            row
        }
    }
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut truncated: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        truncated.push('…');
        truncated
    }
}

/// Pick at most `max_ticks` category indices, spread evenly across the data.
/// Always includes the first and last category when there is more than one.
fn categorical_tick_indices(count: usize, max_ticks: usize) -> Vec<usize> {
    if count == 0 {
        return Vec::new();
    }

    let max_ticks = max_ticks.max(2);
    if count <= max_ticks {
        return (0..count).collect();
    }

    (0..max_ticks)
        .map(|index| index * (count - 1) / (max_ticks - 1))
        .collect()
}

/// How many categorical labels can fit across the current window without
/// overlapping.
fn max_categorical_ticks(labels: &[String], window_width: f32) -> usize {
    let max_chars = labels
        .iter()
        .map(|label| label.chars().count().min(MAX_X_LABEL_CHARS))
        .max()
        .unwrap_or(1);

    // A conservative estimate for the 12px font, plus breathing room between
    // labels. Short month names can therefore all remain visible at normal
    // window sizes, while long dates are thinned out.
    let estimated_label_width = (max_chars as f32 * 7.0 + 24.0).max(60.0);
    let available_width = (window_width - 200.0).max(120.0);

    ((available_width / estimated_label_width).floor() as usize).clamp(2, 20)
}

#[derive(Clone, Debug)]
enum XAxis {
    Numeric {
        lower: f64,
        upper: f64,
        ticks: Vec<f64>,
    },
    Categorical {
        count: usize,
        tick_indices: Vec<usize>,
    },
}

impl XAxis {
    fn from_dataset(data: &Dataset, max_categorical_ticks: usize) -> Self {
        match &data.x {
            XValues::Numeric(values) => {
                let mut lower = f64::INFINITY;
                let mut upper = f64::NEG_INFINITY;

                for value in values {
                    if value.is_finite() {
                        lower = lower.min(*value);
                        upper = upper.max(*value);
                    }
                }

                if !lower.is_finite() || !upper.is_finite() {
                    lower = 0.0;
                    upper = 1.0;
                }

                if (upper - lower).abs() < f64::EPSILON {
                    let padding = if upper.abs() > 1.0 {
                        upper.abs() * 0.5
                    } else {
                        0.5
                    };
                    lower -= padding;
                    upper += padding;
                }

                let ticks = if values.len() <= 1 {
                    vec![lower]
                } else {
                    (0..=4)
                        .map(|index| lower + (upper - lower) * index as f64 / 4.0)
                        .collect()
                };

                Self::Numeric {
                    lower,
                    upper,
                    ticks,
                }
            }
            XValues::Categorical(values) => {
                let count = values.len();
                Self::Categorical {
                    count,
                    tick_indices: categorical_tick_indices(count, max_categorical_ticks),
                }
            }
        }
    }

    fn position(&self, index: usize, data: &Dataset, plot: Bounds<Pixels>) -> Pixels {
        match self {
            Self::Numeric { .. } => {
                let value = data.x.numeric_value(index).unwrap_or(0.0);
                self.numeric_position(value, plot)
            }
            Self::Categorical { count, .. } => {
                if *count <= 1 {
                    plot.origin.x + plot.size.width * 0.5
                } else {
                    plot.origin.x + plot.size.width * (index as f32 / (*count - 1) as f32)
                }
            }
        }
    }

    fn numeric_position(&self, value: f64, plot: Bounds<Pixels>) -> Pixels {
        let Self::Numeric { lower, upper, .. } = self else {
            return plot.origin.x;
        };

        let fraction = if (upper - lower).abs() < f64::EPSILON {
            0.5
        } else {
            ((value - lower) / (upper - lower)).clamp(0.0, 1.0)
        };
        plot.origin.x + plot.size.width * fraction as f32
    }

    fn grid_positions(&self, data: &Dataset, plot: Bounds<Pixels>) -> Vec<Pixels> {
        match self {
            Self::Numeric { ticks, .. } => ticks
                .iter()
                .map(|tick| self.numeric_position(*tick, plot))
                .collect(),
            Self::Categorical { tick_indices, .. } => tick_indices
                .iter()
                .map(|index| self.position(*index, data, plot))
                .collect(),
        }
    }
}

/// A "nice" numeric range with evenly spaced tick marks.
#[derive(Clone, Debug)]
struct AxisScale {
    lower: f64,
    upper: f64,
    ticks: Vec<f64>,
}

impl AxisScale {
    fn from_values(values: impl Iterator<Item = f64>) -> Self {
        let mut min = f64::INFINITY;
        let mut max = f64::NEG_INFINITY;

        for value in values {
            if value.is_finite() {
                min = min.min(value);
                max = max.max(value);
            }
        }

        if !min.is_finite() || !max.is_finite() {
            return Self {
                lower: 0.0,
                upper: 1.0,
                ticks: vec![0.0, 0.2, 0.4, 0.6, 0.8, 1.0],
            };
        }

        if (max - min).abs() < f64::EPSILON {
            let padding = if max.abs() > 1.0 {
                max.abs() * 0.1
            } else {
                1.0
            };
            min -= padding;
            max += padding;
        }

        let data_min = min;
        let data_max = max;

        // Leave a little breathing room above and below the data.
        let padding = (max - min) * 0.04;
        min -= padding;
        max += padding;

        // Do not invent negative ticks for data that sits right on zero (or
        // positive ticks for data that sits right below it). Data far from
        // zero keeps its zoomed-in range.
        let range = data_max - data_min;
        if data_min >= 0.0 && min < 0.0 && data_min < range * 0.1 {
            min = 0.0;
        }
        if data_max <= 0.0 && max > 0.0 && data_max > -range * 0.1 {
            max = 0.0;
        }

        let step = nice_step((max - min) / 5.0);
        let lower = (min / step).floor() * step;
        let upper = (max / step).ceil() * step;
        let tick_count = ((upper - lower) / step).round().max(1.0) as usize;

        let mut ticks = Vec::with_capacity(tick_count + 1);
        for index in 0..=tick_count {
            let tick = lower + step * index as f64;
            // Remove tiny floating point noise such as 0.30000000000000004.
            ticks.push((tick * 1e12).round() / 1e12);
        }

        Self {
            lower,
            upper,
            ticks,
        }
    }

    fn y(&self, value: f64, plot: Bounds<Pixels>) -> Pixels {
        let fraction = if (self.upper - self.lower).abs() < f64::EPSILON {
            0.5
        } else {
            ((value - self.lower) / (self.upper - self.lower)).clamp(0.0, 1.0)
        };
        plot.origin.y + plot.size.height * (1.0 - fraction) as f32
    }
}

fn nice_step(raw_step: f64) -> f64 {
    if !raw_step.is_finite() || raw_step <= 0.0 {
        return 1.0;
    }

    let exponent = raw_step.log10().floor();
    let base = 10f64.powf(exponent);
    let fraction = raw_step / base;

    let nice_fraction = if fraction <= 1.5 {
        1.0
    } else if fraction <= 3.0 {
        2.0
    } else if fraction <= 7.0 {
        5.0
    } else {
        10.0
    };

    nice_fraction * base
}

fn paint_chart(
    bounds: Bounds<Pixels>,
    data: &Dataset,
    x_axis: &XAxis,
    left_scale: &AxisScale,
    right_scale: Option<&AxisScale>,
    colors: &[Rgba],
    window: &mut Window,
) {
    let inset = 6.0;
    let plot_width = bounds.size.width - px(inset * 2.0);
    let plot_height = bounds.size.height - px(inset * 2.0);
    let plot = Bounds {
        origin: point(bounds.origin.x + px(inset), bounds.origin.y + px(inset)),
        size: size(
            if plot_width < px(1.0) {
                px(1.0)
            } else {
                plot_width
            },
            if plot_height < px(1.0) {
                px(1.0)
            } else {
                plot_height
            },
        ),
    };

    window.paint_quad(gpui::quad(
        plot,
        px(0.0),
        rgb(PANEL),
        px(0.0),
        transparent_black(),
        Default::default(),
    ));

    // Horizontal grid lines plus vertical guides.
    let mut grid = PathBuilder::stroke(px(1.0));
    let mut has_grid = false;

    for tick in &left_scale.ticks {
        let y = left_scale.y(*tick, plot);
        grid.move_to(point(plot.origin.x, y));
        grid.line_to(point(plot.origin.x + plot.size.width, y));
        has_grid = true;
    }

    for x in x_axis.grid_positions(data, plot) {
        grid.move_to(point(x, plot.origin.y));
        grid.line_to(point(x, plot.origin.y + plot.size.height));
        has_grid = true;
    }

    if has_grid {
        if let Ok(path) = grid.build() {
            window.paint_path(path, rgb(GRID));
        }
    }

    // Emphasise the zero line when it is inside the range.
    if left_scale.lower < 0.0 && left_scale.upper > 0.0 {
        let y = left_scale.y(0.0, plot);
        let mut zero = PathBuilder::stroke(px(1.0));
        zero.move_to(point(plot.origin.x, y));
        zero.line_to(point(plot.origin.x + plot.size.width, y));
        if let Ok(path) = zero.build() {
            window.paint_path(path, rgb(ZERO_LINE));
        }
    }

    for (index, series) in data.left.iter().enumerate() {
        paint_series(
            data,
            series.values.as_slice(),
            colors[index],
            false,
            x_axis,
            left_scale,
            plot,
            window,
        );
    }

    if let Some(right_scale) = right_scale {
        for (index, series) in data.right.iter().enumerate() {
            paint_series(
                data,
                series.values.as_slice(),
                colors[data.left.len() + index],
                true,
                x_axis,
                right_scale,
                plot,
                window,
            );
        }
    }

    // Frame the plot last so series do not cover it.
    window.paint_quad(gpui::quad(
        plot,
        px(0.0),
        transparent_black(),
        px(1.0),
        rgb(AXIS),
        Default::default(),
    ));
}

#[allow(clippy::too_many_arguments)]
fn paint_series(
    data: &Dataset,
    values: &[Option<f64>],
    color: Rgba,
    dashed: bool,
    x_axis: &XAxis,
    scale: &AxisScale,
    plot: Bounds<Pixels>,
    window: &mut Window,
) {
    let mut builder = PathBuilder::stroke(px(2.2));
    if dashed {
        builder = builder.dash_array(&[px(7.0), px(5.0)]);
    }

    let mut started = false;
    let mut segments = 0usize;

    for (index, value) in values.iter().enumerate() {
        match value {
            Some(value) => {
                let position = point(x_axis.position(index, data, plot), scale.y(*value, plot));

                if started {
                    builder.line_to(position);
                    segments += 1;
                } else {
                    builder.move_to(position);
                    started = true;
                }
            }
            None => started = false,
        }
    }

    if segments > 0 {
        if let Ok(path) = builder.build() {
            window.paint_path(path, color);
        }
    }

    let total_points = values.iter().filter(|value| value.is_some()).count();
    if data.row_count() <= 400 || total_points == 1 {
        let mut dots = PathBuilder::fill();
        let radius = if total_points == 1 { px(3.0) } else { px(2.2) };

        for (index, value) in values.iter().enumerate() {
            if let Some(value) = value {
                add_circle(
                    &mut dots,
                    point(x_axis.position(index, data, plot), scale.y(*value, plot)),
                    radius,
                );
            }
        }

        if total_points > 0 {
            if let Ok(path) = dots.build() {
                window.paint_path(path, color);
            }
        }
    }
}

fn add_circle(builder: &mut PathBuilder, center: gpui::Point<Pixels>, radius: Pixels) {
    builder.move_to(point(center.x + radius, center.y));
    builder.arc_to(
        point(radius, radius),
        px(0.0),
        false,
        false,
        point(center.x - radius, center.y),
    );
    builder.arc_to(
        point(radius, radius),
        px(0.0),
        false,
        false,
        point(center.x + radius, center.y),
    );
    builder.close();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_steps_use_one_two_five() {
        assert!((nice_step(0.9) - 1.0).abs() < 1e-12);
        assert!((nice_step(1.6) - 2.0).abs() < 1e-12);
        assert!((nice_step(4.0) - 5.0).abs() < 1e-12);
        assert!((nice_step(8.0) - 10.0).abs() < 1e-12);
    }

    #[test]
    fn axis_scale_covers_data_and_has_ticks() {
        let scale = AxisScale::from_values([1.0, 2.0, 9.0].into_iter());
        assert!(scale.lower <= 1.0);
        assert!(scale.upper >= 9.0);
        assert!(scale.ticks.len() >= 2);
        assert!(scale.ticks.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn flat_series_gets_a_non_zero_range() {
        let scale = AxisScale::from_values([5.0, 5.0, 5.0].into_iter());
        assert!(scale.upper > scale.lower);
    }

    #[test]
    fn positive_data_does_not_get_negative_ticks() {
        let scale = AxisScale::from_values([0.0, 4.0, 18.9].into_iter());
        assert_eq!(scale.lower, 0.0);
        assert!(scale.ticks.iter().all(|tick| *tick >= 0.0));
    }

    #[test]
    fn positive_data_far_from_zero_keeps_its_range() {
        let scale = AxisScale::from_values([80.0, 180.0, 290.0].into_iter());
        assert!(scale.lower > 0.0);
        assert!(scale.upper < 400.0);
    }

    #[test]
    fn categorical_ticks_do_not_grow_with_the_data() {
        let ticks = categorical_tick_indices(1000, 10);

        assert_eq!(ticks.len(), 10);
        assert_eq!(ticks.first(), Some(&0));
        assert_eq!(ticks.last(), Some(&999));
        assert!(ticks.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn categorical_ticks_show_every_point_when_they_fit() {
        assert_eq!(categorical_tick_indices(5, 10), vec![0, 1, 2, 3, 4]);
        assert_eq!(categorical_tick_indices(0, 10), Vec::<usize>::new());
    }

    #[test]
    fn short_labels_all_fit_on_a_normal_window() {
        let months: Vec<String> = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ]
        .iter()
        .map(|month| month.to_string())
        .collect();

        assert!(max_categorical_ticks(&months, 1180.0) >= months.len());
    }
}
