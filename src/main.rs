// ============================================================
// Real-time terminal audio visualizer – smooth UI
// ============================================================

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    SampleFormat, StreamConfig,
};
use crossterm::{
    event::{self, Event, KeyCode},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Alignment, Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    widgets::{BarChart, Block, Borders, Paragraph},
    Terminal,
};
use rustfft::{num_complex::Complex, FftPlanner};
use std::error::Error;
use std::sync::{Arc, Mutex};
use std::time::Duration;

// ------------------------------------------------------------
// Configuration
// ------------------------------------------------------------
const TARGET_SAMPLE_RATE: u32 = 44100;
const FFT_SIZE: usize = 1024;
const NUM_BARS: usize = 40;
const UI_REFRESH_MS: u64 = 30;        // 30 ms ≈ 33 FPS
const MIN_FREQ: f32 = 20.0;
const MAX_FREQ: f32 = 20000.0;
const AMPLITUDE_SMOOTH: f32 = 0.6;    // Gamma for brightness curve
const SMOOTHING_FACTOR: f32 = 0.3;    // 0.0 = no change, 1.0 = instant (lower = smoother)

// ------------------------------------------------------------
// Shared state
// ------------------------------------------------------------
struct SharedState {
    audio_buffer: Vec<f32>,
    raw_spectrum: Vec<f32>,
    smoothed_spectrum: Vec<f32>,
}

impl SharedState {
    fn new() -> Self {
        Self {
            audio_buffer: Vec::with_capacity(FFT_SIZE),
            raw_spectrum: vec![0.0; NUM_BARS],
            smoothed_spectrum: vec![0.0; NUM_BARS],
        }
    }
}

// ------------------------------------------------------------
// Main
// ------------------------------------------------------------
fn main() -> Result<(), Box<dyn Error>> {
    // ----- Audio device & config ---------------------------------
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .expect("No input device found. Check your microphone.");
    println!("Using input device: {}", device.name()?);

    let default_config = device.default_input_config()?;
    
    let config = match device.supported_input_configs() {
        Ok(configs) => {
            let mut best = None;
            let mut best_diff = u32::MAX;
            for cfg in configs {
                if cfg.channels() == 1 && cfg.sample_format() == SampleFormat::F32 {
                    let rate = cfg.max_sample_rate().0;
                    let diff = (rate as i32 - TARGET_SAMPLE_RATE as i32).abs() as u32;
                    if diff < best_diff {
                        best_diff = diff;
                        best = Some(cfg);
                    }
                }
            }
            if let Some(cfg) = best {
                StreamConfig {
                    channels: cfg.channels(),
                    sample_rate: cfg.max_sample_rate(),
                    buffer_size: cpal::BufferSize::Default,
                }
            } else {
                default_config.into()
            }
        }
        Err(_) => default_config.into(),
    };

    let sample_rate = config.sample_rate.0;
    let channels = config.channels as usize;

    let state = Arc::new(Mutex::new(SharedState::new()));

    // ----- FFT & window -----------------------------------------
    let mut planner = FftPlanner::new();
    let fft = planner.plan_fft_forward(FFT_SIZE);
    let window: Vec<f32> = (0..FFT_SIZE)
        .map(|i| 0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / (FFT_SIZE - 1) as f32).cos()))
        .collect();

    // ----- Audio stream callback --------------------------------
    let state_capture = state.clone();
    let stream = device.build_input_stream(
        &config,
        move |data: &[f32], _: &cpal::InputCallbackInfo| {
            let mut guard = state_capture.lock().unwrap();
            for chunk in data.chunks(channels) {
                let mono = if channels == 1 {
                    chunk[0]
                } else {
                    chunk.iter().sum::<f32>() / channels as f32
                };
                guard.audio_buffer.push(mono);
                
                if guard.audio_buffer.len() >= FFT_SIZE {
                    let mut chunk = vec![0.0; FFT_SIZE];
                    chunk.copy_from_slice(&guard.audio_buffer[0..FFT_SIZE]);
                    for (i, v) in chunk.iter_mut().enumerate() {
                        *v *= window[i];
                    }
                    let mut buffer: Vec<Complex<f32>> = chunk.iter().map(|&x| Complex::new(x, 0.0)).collect();
                    fft.process(&mut buffer);
                    
                    let mut magnitudes = vec![0.0; FFT_SIZE / 2];
                    for (i, c) in buffer.iter().enumerate().take(FFT_SIZE / 2) {
                        magnitudes[i] = (c.norm() / FFT_SIZE as f32).sqrt();
                    }

                    let mut raw = vec![0.0; NUM_BARS];
                    let bin_width = sample_rate as f32 / FFT_SIZE as f32;
                    for bar in 0..NUM_BARS {
                        let freq_start = MIN_FREQ * (MAX_FREQ / MIN_FREQ).powf(bar as f32 / NUM_BARS as f32);
                        let freq_end = MIN_FREQ * (MAX_FREQ / MIN_FREQ).powf((bar + 1) as f32 / NUM_BARS as f32);
                        let bin_start = (freq_start / bin_width) as usize;
                        let bin_end = (freq_end / bin_width) as usize;
                        let mut sum = 0.0;
                        let mut cnt = 0;
                        for bin in bin_start..=bin_end.min(FFT_SIZE / 2 - 1) {
                            sum += magnitudes[bin];
                            cnt += 1;
                        }
                        raw[bar] = if cnt > 0 { sum / cnt as f32 } else { 0.0 };
                    }

                    // Normalize raw values
                    let max_mag = raw.iter().fold(0.0f32, |a, &b| a.max(b));
                    if max_mag > 0.001 {
                        for val in &mut raw {
                            *val = (*val / max_mag).clamp(0.0, 1.0);
                            *val = val.powf(AMPLITUDE_SMOOTH);
                        }
                    }

                    // Apply exponential smoothing
                    for i in 0..NUM_BARS {
                        let prev = guard.smoothed_spectrum[i];
                        let new = prev * (1.0 - SMOOTHING_FACTOR) + raw[i] * SMOOTHING_FACTOR;
                        guard.smoothed_spectrum[i] = new;
                    }

                    guard.raw_spectrum = raw;
                    guard.audio_buffer.clear();
                }
            }
        },
        |err| eprintln!("Audio error: {}", err),
        None,
    )?;

    stream.play()?;

    // ----- UI Preparation ---------------------------------------
    // Pre-calculate frequency labels (Fixes the memory leak!)
    let mut labels = Vec::with_capacity(NUM_BARS);
    for bar in 0..NUM_BARS {
        let freq = MIN_FREQ * (MAX_FREQ / MIN_FREQ).powf(bar as f32 / NUM_BARS as f32);
        if freq < 1000.0 {
            labels.push(format!("{:.0}", freq));
        } else {
            labels.push(format!("{:.1}k", freq / 1000.0));
        }
    }

    // ----- Terminal UI ------------------------------------------
    enable_raw_mode()?;
    let mut stdout = std::io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let state_ui = state.clone();
    'ui: loop {
        terminal.draw(|f| {
            let guard = state_ui.lock().unwrap();
            let spectrum = guard.smoothed_spectrum.clone(); 
            drop(guard); 

            // Create layout chunks (Visualizer on top, footer on bottom)
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Min(10),     // Visualizer gets remaining space
                    Constraint::Length(3),   // Footer gets exactly 3 lines
                ].as_ref())
                .split(f.area());

            // Build the bar chart data
            let bars: Vec<(&str, u64)> = spectrum
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    (labels[i].as_str(), (v * 100.0) as u64)
                })
                .collect();

            // Render highly-styled BarChart
            let chart = BarChart::default()
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(" 🎵 Smooth Real-Time Audio Spectrum ")
                        .border_style(Style::default().fg(Color::Cyan))
                )
                .data(&bars)
                .bar_width(3) // Slightly wider for better text fit
                .bar_gap(1)
                .bar_style(Style::default().fg(Color::Magenta))
                .value_style(
                    Style::default()
                        .bg(Color::Magenta)
                        .fg(Color::Black)
                        .add_modifier(Modifier::BOLD)
                )
                .max(100);
            
            f.render_widget(chart, chunks[0]);

            // Render Footer
            let footer = Paragraph::new("Press 'q' to quit")
                .block(Block::default().borders(Borders::ALL))
                .style(Style::default().fg(Color::DarkGray))
                .alignment(Alignment::Center);

            f.render_widget(footer, chunks[1]);
        })?;

        if event::poll(Duration::from_millis(UI_REFRESH_MS))? {
            if let Event::Key(key) = event::read()? {
                if key.code == KeyCode::Char('q') {
                    break 'ui;
                }
            }
        }
    }

    stream.pause()?;
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    Ok(())
}