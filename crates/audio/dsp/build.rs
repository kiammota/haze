// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

fn main() {
    #[cfg(feature = "native-stretch")]
    build_signalsmith_stretch();
}

#[cfg(feature = "native-stretch")]
fn build_signalsmith_stretch() {
    println!("cargo::rerun-if-changed=csrc/stretch_wrapper.cpp");
    println!("cargo::rerun-if-changed=csrc/signalsmith-stretch/signalsmith-stretch.h");
    println!("cargo::rerun-if-changed=csrc/signalsmith-linear/stft.h");
    println!("cargo::rerun-if-changed=csrc/signalsmith-linear/fft.h");

    cc::Build::new()
        .cpp(true)
        .std("c++14")
        .file("csrc/stretch_wrapper.cpp")
        .include("csrc")
        .include("csrc/signalsmith-stretch")
        .warnings(false)
        .compile("haze_signalsmith_stretch");
}
