# Documentation Template

Every major topic page follows this structure. **Omit sections that don't
apply.** Never pad a section with filler.

```markdown
# Topic

## Overview
## Why It Matters
## Prerequisites
## How It Works
## Internal Mechanics
## Syntax and API
## Basic Example
## Intermediate Example
## Advanced Example
## Real-World Use Cases
## Best Practices
## Common Mistakes
## Anti-Patterns
## Performance Considerations
## Memory Considerations
## Safety Considerations
## Architectural Considerations
## Testing
## Exercises
## Summary
## Official References
```

## Rules

1. **Code comes from tested files.** Use mdBook includes with anchors
   (shown escaped here; drop the leading backslash):
   ```text
   \{{#include ../../examples/beginner/src/variables.rs:mutability}}
   ```
   and mark the fence `rust,ignore`, because the snippet is tested in its
   crate, not by `mdbook test`. Put a plain link to the source file next to
   it for GitHub readers.
2. **Inline snippets** must be self-contained, std-only and compilable.
   Use `text` fences for compiler output and pseudocode.
3. **Invalid code** lives in `compile_fail` doctests inside a crate, and
   the page shows the captured compiler output in a `text` fence.
4. **Claims are labelled**: *language guarantee*, *implementation detail
   (rustc version X)*, *nightly-only*, *community convention* or *our
   recommendation*.
5. **Numbers are measured or absent.** Record hardware, OS, rustc version,
   profile, dataset and method next to any measurement.
6. **References** link to official documentation, RFCs, or the project's own docs.
