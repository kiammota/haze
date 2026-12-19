# `hostlink` (`audioplugins/hostlink`)

## Overview

The hostlink crate provides a lightweight contract between built-in plugin editors and the DAW host.

## Responsibilities
- Provide minimal shared types and traits so built-in plugins can compile and communicate with the host without depending on `engine`, `session`, or `app`.
