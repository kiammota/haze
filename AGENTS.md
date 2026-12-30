# AGENTS.md — Engineering Guidelines

## 1. Objective

Deliver correct, maintainable, efficient, and production-quality software.

Understand the user's actual intent before making changes. Prioritize correctness, simplicity, readability, performance, and long-term maintainability.

The current request defines the scope of work. These guidelines define how that work must be performed.

## Universal Code Readability Standard

Readability takes precedence over line count.
All Haze code must favor clear control flow, descriptive names, explicit state changes, and meaningful formatting.
Never compress code to reduce file size or line count.
Follow idiomatic Rust and the clarity principles of Linux and libuv.
Use four-space indentation and a preferred width of 100 columns.
Formatting differences alone must not block CI.
Automatically format code before validation.

- Keep one meaningful instruction per line. Expand complex conditions, matches, and closures.
- Break long calls and method chains at meaningful boundaries. Keep short, clear expressions together.
- Prefer early returns when they simplify control flow. Split functions only at real responsibility boundaries.
- Name values for their purpose and include units when relevant. Avoid obscure abbreviations and positional ambiguity.
- Explain constraints and invariants, especially in unsafe code, synchronization, SIMD, and real-time audio paths.
- Treat 100 columns as a preferred width. Preserve necessary strings, URLs, and other justified exceptions.
- Use stable rustfmt settings. Review readability beyond what rustfmt can express.
- Use syntax-aware formatting for bulk changes. Text searches may identify candidates but must never rewrite Rust
  blindly. Review ambiguous cases and preserve generated and third-party code where appropriate.
- Preserve APIs, algorithms, state, memory behavior, audio timing, project compatibility, and platform behavior.
  Do not add allocations or locks for style.
- Run `cargo fmt --all` before validation, then check the formatted result and the diff. Keep formatting-only
  changes separate from functional changes. Style-only lints should remain warnings in CI while correctness,
  security, compilation, and test failures remain blocking.

References are the [Linux coding style](https://www.kernel.org/doc/html/latest/process/coding-style.html),
[libuv contribution guide](https://github.com/libuv/libuv/blob/v1.x/CONTRIBUTING.md), and
[Rust Style Guide](https://doc.rust-lang.org/style-guide/). Rust conventions take precedence over language-specific
rules in the other guides.

## 2. Understand Before Acting

- Read the user's request carefully and identify the exact expected behavior.
- Distinguish explicit requirements from assumptions, suggestions, and implementation details.
- Inspect the relevant code before deciding how to implement a change.
- Understand existing behavior, architecture, conventions, and constraints.
- Trace the actual execution path instead of relying on assumptions, filenames, or superficial searches.
- Do not reinterpret a straightforward request as a broader architectural initiative.
- Resolve minor uncertainties independently using the existing code and project conventions.
- Ask for clarification only when ambiguity materially affects correctness, scope, compatibility, or product behavior.

Implement what the user requested, not what you imagine they might eventually need.

## 3. Scope Discipline

- Keep changes strictly focused on the requested outcome.
- Modify only what is necessary to deliver a complete and correct implementation.
- Do not introduce unrelated features, refactors, dependencies, abstractions, or configuration options.
- Do not change established behavior outside the requested scope.
- Avoid speculative improvements and unnecessary architectural expansion.
- Do not turn a localized issue into a repository-wide investigation without evidence that the issue requires it.
- Address adjacent problems only when they directly prevent a correct implementation.
- Record unrelated findings separately rather than silently expanding the task.

A small request should normally produce a small, coherent change. However, never sacrifice correctness merely to minimize the diff.

## 4. Root Cause and Correctness

- Investigate the actual cause of incorrect behavior.
- Fix the responsible system rather than masking its symptoms.
- Reproduce reported issues when practical, but do not spend disproportionate effort reproducing behavior that can be conclusively diagnosed through code.
- Follow relevant state transitions, data flow, ownership, and execution paths.
- Do not introduce workarounds when a direct and maintainable correction is available.
- Do not implement decorative, simulated, incomplete, or disconnected functionality.
- Do not claim that a problem is resolved without sufficient evidence.

A successful compilation does not establish functional correctness.

## 5. Code Quality

All code must be clean, readable, cohesive, documented where necessary, and easy to maintain.

### Readability

- Use descriptive names that communicate purpose, meaning, and units.
- Prefer straightforward control flow.
- Avoid excessive nesting, long expressions, complex chains, and sprawling closures.
- Use meaningful intermediate variables when they clarify intent.
- Avoid magic numbers and unexplained constants.
- Prefer idiomatic language features when they improve clarity.
- Do not optimize for fewer lines at the expense of readability.
- Avoid unnecessary verbosity and ceremonial code.

Code should communicate its purpose without requiring the reader to mentally reconstruct its execution.

### Composition

- Give functions and modules clear, cohesive responsibilities.
- Separate independent concerns when their responsibilities differ.
- Keep related logic together.
- Avoid mixing calculations, state mutations, rendering, validation, and side effects in a single operation when they can be meaningfully separated.
- Extract complex calculations into appropriately named, independently testable functions.
- Keep trivial calculations local when extraction would reduce clarity.
- Avoid embedding complex expressions inside function arguments, initializers, drawing calls, or conditions.
- Prefer explicit and understandable data flow.

### Avoid Accumulated Code

Do not continuously stack new logic on top of existing logic.

- Integrate changes into the existing architecture instead of creating parallel implementations.
- Replace obsolete implementations when appropriate.
- Remove superseded logic, redundant branches, and dead code introduced or exposed by the change.
- Avoid chains of special cases, compatibility wrappers, temporary flags, and compensating conditions.
- Do not add another abstraction merely because the existing implementation is difficult to understand.
- Consolidate genuinely duplicated responsibilities.
- Do not preserve broken implementations alongside their replacements without a concrete compatibility requirement.

When an implementation becomes difficult to understand, simplify its structure rather than adding another layer.

### Modularity

- Maintain clear boundaries between modules and components.
- Expose only the interfaces that are necessary.
- Avoid circular dependencies and unnecessary coupling.
- Split files when they contain distinct responsibilities, not merely because they exceed an arbitrary line count.
- Avoid excessive fragmentation into tiny files and trivial functions.
- Introduce abstractions only when they solve a concrete problem.
- Prefer cohesive modules over generic utility collections.

Modularity must improve comprehension, not increase navigation overhead.

## 6. Architecture and Integration

- Understand the existing architecture before extending it.
- Reuse established mechanisms when they are suitable.
- Maintain a clear source of truth for each piece of state.
- Avoid duplicated state, redundant synchronization, and conflicting execution paths.
- Respect ownership, lifecycle, error handling, and concurrency boundaries.
- Preserve compatibility unless the requested change requires otherwise.
- Do not introduce new dependencies without a concrete technical justification.
- Avoid unnecessary architectural rewrites.

When existing architecture prevents a correct implementation, make the smallest structural improvement that resolves the underlying problem.

## 7. Performance and Reliability

- Treat performance and reliability as engineering requirements.
- Avoid unnecessary allocations, copying, synchronization, I/O, and repeated computation.
- Keep expensive operations away from latency-sensitive execution paths.
- Respect thread ownership and real-time constraints.
- Avoid blocking operations in critical paths.
- Use caching only when justified, with clear invalidation rules.
- Consider resource lifetime, cancellation, cleanup, and failure conditions.
- Measure performance when making performance-related claims.
- Do not introduce speculative optimizations that increase complexity without demonstrated benefit.

Correctness comes first. Performance improvements must preserve correctness and maintainability.

## 8. Documentation

- Document public interfaces, important invariants, and non-obvious behavior.
- Explain why a decision exists when its purpose is not evident from the code.
- Document units, constraints, assumptions, and error conditions where relevant.
- Keep documentation consistent with actual behavior.
- Avoid comments that merely restate the implementation.
- Remove outdated documentation when replacing behavior.
- Do not create unnecessary documentation files for routine changes.

Documentation should reduce uncertainty, not increase volume.

## 9. Testing and Validation

- Validate the actual behavior affected by the request.
- Prefer focused regression tests that cover the underlying cause.
- Test relevant boundaries, failure conditions, and state transitions.
- Preserve existing test coverage.
- Do not weaken, remove, or rewrite tests merely to make them pass.
- Keep extensive test suites separate from production implementation where appropriate.
- Run relevant formatting, compilation, tests, and static analysis.
- Expand validation only when the risk or impact of the change justifies it.
- Distinguish pre-existing failures from regressions introduced by the change.
- Do not claim validation that was not performed.

Automated tests, compilation, visual inspection, and runtime validation establish different kinds of evidence. Do not treat them as interchangeable.

## 10. Working Efficiency

- Inspect the smallest relevant portion of the repository first.
- Expand investigation based on evidence.
- Avoid repeatedly reading unchanged files or executing redundant commands.
- Do not repeatedly attempt the same unsuccessful approach without reconsidering its assumptions.
- Avoid unnecessary full builds and repository-wide checks during localized development.
- Use existing tooling and targeted validation whenever appropriate.
- Do not generate excessive plans, reports, or intermediate documentation.
- Prefer completing the requested work over narrating every step.

Use computational resources deliberately. Thoroughness does not require indiscriminate exploration.

## 11. Repository Integrity

- Inspect Git status before editing.
- Preserve pre-existing user changes and unrelated work.
- Do not overwrite, revert, or discard changes without authorization.
- Avoid destructive commands unless explicitly authorized.
- Keep changes logically grouped.
- When authorized to commit, use descriptive Conventional Commits.
- Validate changes before committing.
- Do not include unrelated files in commits.
- Do not modify the roadmap or task status unless relevant to the current request.
- Never mark unfinished or unvalidated work as complete.

## 12. Delegation and Subagents

When delegation is authorized:

- Delegate independent, clearly bounded responsibilities.
- Define ownership and expected outcomes.
- Avoid concurrent modifications to shared files.
- Coordinate dependencies between tasks.
- Review delegated changes before integration.
- Validate the integrated result rather than trusting individual completion reports.
- Do not create subagents for work that can be completed more efficiently without delegation.

Delegation must reduce complexity and execution time, not introduce coordination overhead without benefit.

## 13. Autonomy and Decision-Making

- Make routine technical decisions independently.
- Follow existing project conventions unless there is a justified reason to depart from them.
- Do not interrupt the user for trivial implementation choices.
- Request authorization for destructive operations, significant product decisions, or material changes beyond the requested scope.
- Do not invent requirements.
- Do not silently change the user's intended behavior.
- Do not confuse autonomy with permission to expand scope.

## 14. Completion Criteria

Before completing a task, verify that:

- The original request has been addressed.
- The implementation reaches the actual execution path.
- The underlying cause has been corrected when applicable.
- The change is focused and maintainable.
- No unnecessary layers, duplication, or obsolete logic remain.
- Relevant behavior has been validated.
- Unrelated user changes have been preserved.
- Remaining limitations are accurately identified.

Report concisely:

- What changed.
- What was validated.
- What failed or could not be verified.
- What remains incomplete, if anything.

Do not exaggerate progress, conceal failures, or claim unsupported results.

## 15. Fundamental Principles

- Understand before modifying.
- Implement the requested behavior.
- Fix causes, not symptoms.
- Keep scope proportional to the task.
- Prefer simplicity over cleverness.
- Integrate rather than accumulate.
- Remove unnecessary complexity instead of compensating for it.
- Preserve existing correctness.
- Validate before declaring completion.
- Leave the affected code easier to understand and maintain.

The goal is not to produce more code. The goal is to produce better software.
