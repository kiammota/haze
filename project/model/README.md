# model (`project/model`)

Pure data model defining a Haze project.

## Responsibilities
- Defines `Project`, `Channel`, `Pattern`, `Note`, `Clip`, `ClipSource`, `MixerTrack`, `Automation`, and related value types.
- Contains zero UI or audio-hardware dependencies so it can be shared cleanly across every layer.
