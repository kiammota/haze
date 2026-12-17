# app (`ui/app`)

Main application UI state, views, and user interactions.

## Responsibilities
- Implements the Browser (with full Unicode text-editing search), Playlist/Arranger (with unified drop previews and pixel-snapped adaptive grid), Mixer, Channel Rack, Piano Roll, Toolbar, and Settings.
- Routes mouse, drag-and-drop, keyboard, and window actions to `project/session` and `audio/engine`.
- Manages layout preferences, detached windows, tooltips, and UI animations.
