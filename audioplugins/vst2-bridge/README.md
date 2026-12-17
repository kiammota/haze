# vst2-bridge (`audioplugins/vst2-bridge`)

Out-of-process 32-bit VST2 bridge.

## Responsibilities
- Hosts 32-bit VST2 plugins in a separate helper process (`lemonstudio-bridge32`) and communicates audio, MIDI, and parameters over IPC with `audioplugins/vst2`.
