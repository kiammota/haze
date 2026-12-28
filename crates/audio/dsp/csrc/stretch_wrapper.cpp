/* Copyright (C) 2026 Kiam Mota
 * SPDX-License-Identifier: GPL-3.0-or-later
 * This file is part of Haze.
 */

//
// Minimal C ABI wrapper around Signalsmith Stretch (MIT licence, Signalsmith Audio),
// compiled directly via `cc` so `dsp` builds without `bindgen` or `libclang`.

#include <signalsmith-stretch.h>

#include <stdbool.h>
#include <stddef.h>

namespace {

class InterleavedConstBuffer {
    const float *data;
    size_t channel_count;

public:
    InterleavedConstBuffer(const float *data, int channels)
        : data(data), channel_count(static_cast<size_t>(channels)) {}

    class ChannelView {
        const float *data;
        size_t channel;
        size_t stride;

    public:
        ChannelView(const float *data, size_t channel, size_t stride)
            : data(data), channel(channel), stride(stride) {}

        float operator[](size_t offset) const {
            return data[(offset * stride) + channel];
        }
    };

    ChannelView operator[](size_t channel) const {
        return ChannelView(data, channel, channel_count);
    }
};

class InterleavedMutBuffer {
    float *data;
    size_t channel_count;

public:
    InterleavedMutBuffer(float *data, int channels)
        : data(data), channel_count(static_cast<size_t>(channels)) {}

    class ChannelView {
        float *data;
        size_t channel;
        size_t stride;

    public:
        ChannelView(float *data, size_t channel, size_t stride)
            : data(data), channel(channel), stride(stride) {}

        float &operator[](size_t offset) {
            return data[(offset * stride) + channel];
        }

        float operator[](size_t offset) const {
            return data[(offset * stride) + channel];
        }
    };

    ChannelView operator[](size_t channel) {
        return ChannelView(data, channel, channel_count);
    }
};

} // namespace

struct haze_signalsmith_stretch {
    signalsmith::stretch::SignalsmithStretch<float> instance;
    int channel_count;
};

extern "C" {

haze_signalsmith_stretch *haze_signalsmith_create_preset_default(int channel_count, float sample_rate) {
    auto *handle = new haze_signalsmith_stretch;
    handle->channel_count = channel_count;
    handle->instance.presetDefault(channel_count, sample_rate);
    return handle;
}

void haze_signalsmith_destroy(haze_signalsmith_stretch *handle) {
    delete handle;
}

void haze_signalsmith_reset(haze_signalsmith_stretch *handle) {
    handle->instance.reset();
}

size_t haze_signalsmith_input_latency(const haze_signalsmith_stretch *handle) {
    return static_cast<size_t>(handle->instance.inputLatency());
}

size_t haze_signalsmith_output_latency(const haze_signalsmith_stretch *handle) {
    return static_cast<size_t>(handle->instance.outputLatency());
}

void haze_signalsmith_set_transpose_factor(
    haze_signalsmith_stretch *handle,
    float multiplier,
    float tonality_limit
) {
    handle->instance.setTransposeFactor(multiplier, tonality_limit);
}

void haze_signalsmith_set_formant_factor(
    haze_signalsmith_stretch *handle,
    float multiplier,
    int compensate_pitch
) {
    handle->instance.setFormantFactor(multiplier, compensate_pitch != 0);
}

void haze_signalsmith_seek(
    haze_signalsmith_stretch *handle,
    const float *input,
    size_t input_frames,
    double playback_rate
) {
    InterleavedConstBuffer interleaved(input, handle->channel_count);
    handle->instance.seek(interleaved, static_cast<int>(input_frames), playback_rate);
}

void haze_signalsmith_process(
    haze_signalsmith_stretch *handle,
    const float *input,
    size_t input_frames,
    float *output,
    size_t output_frames
) {
    InterleavedConstBuffer interleaved_in(input, handle->channel_count);
    InterleavedMutBuffer interleaved_out(output, handle->channel_count);
    handle->instance.process(
        interleaved_in,
        static_cast<int>(input_frames),
        interleaved_out,
        static_cast<int>(output_frames)
    );
}

void haze_signalsmith_flush(
    haze_signalsmith_stretch *handle,
    float *output,
    size_t output_frames
) {
    InterleavedMutBuffer interleaved_out(output, handle->channel_count);
    handle->instance.flush(interleaved_out, static_cast<int>(output_frames));
}

bool haze_signalsmith_exact(
    haze_signalsmith_stretch *handle,
    const float *input,
    size_t input_frames,
    float *output,
    size_t output_frames
) {
    InterleavedConstBuffer interleaved_in(input, handle->channel_count);
    InterleavedMutBuffer interleaved_out(output, handle->channel_count);
    return handle->instance.exact(
        interleaved_in,
        static_cast<int>(input_frames),
        interleaved_out,
        static_cast<int>(output_frames)
    );
}

} // extern "C"
