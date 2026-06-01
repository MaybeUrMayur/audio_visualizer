# 🎵 Real‑Time Audio Spectrum Visualizer

A terminal‑based real‑time audio spectrum analyzer written in **Rust**.  
Captures microphone input, computes FFT, and displays a smooth, animated bar chart of frequency content – all inside your terminal.

## ✨ Features

- **Real‑time audio capture** – uses your default microphone (or any input device).
- **FFT & spectrum analysis** – converts audio samples to frequency magnitudes.
- **Logarithmic frequency scaling** – matches human hearing (low bass on the left, high treble on the right).
- **Smooth animations** – exponential smoothing makes bars move fluidly.
- **Cross‑platform** – works on Windows, macOS, and Linux.
- **Pure terminal UI** – built with `ratatui` and `crossterm`, no GUI libraries needed.

## 🚀 Getting Started

### Prerequisites

- [Rust](https://rustup.rs/) (1.70 or later)
- A working microphone (or system audio input)
- Terminal with ANSI color support (Windows Terminal, macOS Terminal, any modern Linux terminal)

### Installation

Create a new Rust project:

```bash
cargo new audio_visualizer
cd audio_visualizer
