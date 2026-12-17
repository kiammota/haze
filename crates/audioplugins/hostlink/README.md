# hostlink (`audioplugins/hostlink`)

Lightweight contract between plugin editors and the DAW host.

## Responsibilities
- Provides minimal shared types and traits so the 29 bundled plugins can compile and communicate with the host without depending on `engine`, `session`, or `app`.
