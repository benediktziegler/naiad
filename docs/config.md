# Config in the diagram

A diagram can carry its own config, in its front matter or in `%%{init: …}%%` directives, as in
Mermaid. naiad merges it over the render options the way Mermaid merges it over `initialize()`:
front matter first, then each directive in order, objects merged key by key.

```
---
config:
  theme: forest
  pie:
    textPosition: 0.5
---
%%{init: {"themeVariables": {"pie1": "#ff6347"}}}%%
pie
  "Dogs" : 386
  "Cats" : 85
```

As in Mermaid, diagram text cannot set the integrator's keys (`securityLevel`, `maxEdges`, …),
and unknown keys, values with markup and unsafe theme variables are dropped; each drop is a
warning (`CONFIG_SECURE_KEY`, `CONFIG_UNKNOWN_KEY`, `CONFIG_UNSAFE_VALUE`, …).
