# Project model

This crate defines the shared Haze project model used by the editor, engine and
native HZ codec. Modules group channels, patterns, playlist, mixer, automation,
plugins and project settings. The model has no UI or audio-device dependencies.

FLP-specific import logic belongs to [flpcompat](../../flpcompat/README.md).
