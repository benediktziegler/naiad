# Themes

Every theme Mermaid 13 ships is ported: `default` (the default, Mermaid 13's new indigo look),
`dark`, `redux-color`, `redux`, `redux-dark`, `redux-dark-color`, `classic` and `classic-dark`
(the classic Mermaid colours; `classic` was named `default` before Mermaid 13.0.0-beta.6),
`forest`, `neutral`, `base`, `neo` and `neo-dark`, plus `auto`, which switches to `dark` under
`prefers-color-scheme: dark`. `themeVariables` overrides
a theme's values, and the colours derived from them follow, as in Mermaid:

```sh
naiad render diagram.mmd --options '{"theme":"base","themeVariables":{"primaryColor":"#ffd6a5"}}'
```

Colours are written as CSS variables, so a page can also restyle a rendered diagram by setting
`--mermaid-primaryColor` and the like.
