# Documentation style

## Overview

Haze documentation is written in English. These conventions apply to Markdown pages, README files, code comments, and public API documentation throughout the repository.

## Structure

- Start each standalone technical page with a descriptive level-one title and a concise overview of its purpose and scope.
- Use `Overview` as the first section of technical pages. Module READMEs follow it with `Responsibilities` or `Modules`. Legal notices and generated templates retain their required formats.
- Use sentence case for section headings. Keep established product names, API identifiers, and protocol names in their original form.
- Describe responsibilities with parallel, action-led bullet points. Explain how a module interacts with neighboring components and identify important constraints.
- Add sections for usage, configuration, examples, verification, and limitations when they are relevant. Avoid empty sections.
- Preserve existing specification section numbers, normative language, and stable link targets when updating a specification.

## Technical content

- Use exact paths, commands, parameter names, units, and error messages. Format code identifiers and paths with backticks.
- Explain what a command does and state its prerequisites or platform requirements where needed.
- Link to related repository pages with relative paths. Prefer one authoritative explanation and link to it from other pages.
- Record measured results with the test conditions and distinguish automated checks from manual validation.
- Preserve legal notices, third-party attribution, and quoted source material. Translate surrounding explanations into English.

## Reviewing changes

Check that the page is accurate for the current code, links resolve, examples remain usable, and headings follow the conventions above. Update related pages when behavior or interfaces change.
